"""Boot Waydroid from our own Android images for one test run, then put everything back.

Plan stage W1 onward (docs/WAYDROID_PATCHES.md). Runs as root on the phone with
the Waydroid session stopped. `switch()` does, in order:

1. Copies the images (hashes checked) into IMAGES, a directory of our own.
2. Moves Android's data aside (one rename, so the original files themselves are
   kept untouched) and gives Android a full copy to use instead.
3. Points `images_path` in Waydroid's configuration at IMAGES and restarts the
   container manager so it reads the change.

`restore()` undoes these in reverse: the configuration and properties files get
their original bytes back, the container manager restarts, the copy Android
used is deleted, the original data is renamed back and compared with its
manifest from before the run, and IMAGES is removed.

With no `source`, only step 2 runs: Waydroid keeps its own images, and the
run's changes to Android's data (settings, remembered window modes) are thrown
away afterwards.
"""
import hashlib, os, shutil, stat, subprocess, time
from pathlib import Path

WAYDROID = Path('/var/lib/waydroid')
CONFIG = WAYDROID / 'waydroid.cfg'
PROPERTIES = WAYDROID / 'waydroid.prop'
OFFICIAL = WAYDROID / 'images'
IMAGES = WAYDROID / 'images-tarot'
DATA = Path('/home/user/.local/share/waydroid/data')
ORIGINAL = Path('/home/user/.local/share/waydroid/data.tarot-original')
NAMES = ('system.img', 'vendor.img')


def digest(path):
    h = hashlib.sha256()
    with open(path, 'rb') as stream:
        for block in iter(lambda: stream.read(1 << 20), b''):
            h.update(block)
    return h.hexdigest()


def xattrs(path):
    try:
        names = os.listxattr(path, follow_symlinks=False)
    except OSError:
        return {}
    return {n: os.getxattr(path, n, follow_symlinks=False).hex() for n in sorted(names)}


def tree(root):
    """Everything about a directory tree that the restore must keep."""
    out = {}
    root = Path(root)
    paths = [root]
    for directory, dirs, files in os.walk(root):
        dirs.sort()
        paths += [Path(directory, name) for name in sorted(dirs + files)]
    for path in paths:
        s = path.lstat()
        row = dict(mode=s.st_mode, uid=s.st_uid, gid=s.st_gid, xattrs=xattrs(path))
        if stat.S_ISREG(s.st_mode):
            row.update(size=s.st_size, mtime=s.st_mtime_ns, sha256=digest(path))
        elif stat.S_ISLNK(s.st_mode):
            row['target'] = os.readlink(path)
        elif not stat.S_ISDIR(s.st_mode):
            row['rdev'] = s.st_rdev
        out[path.relative_to(root).as_posix()] = row
    return out


def copy_tree(source, target):
    """Copy with owners, modes, times, extended attributes, hard links and special files."""
    links = {}
    os.mkdir(target)
    pending = []
    for directory, dirs, files in os.walk(source):
        dirs.sort()
        relative = Path(directory).relative_to(source)
        for name in sorted(dirs + files):
            a, b = Path(directory, name), Path(target, relative, name)
            s = a.lstat()
            if stat.S_ISDIR(s.st_mode):
                os.mkdir(b)
                pending.append((a, b, s))
                continue
            if stat.S_ISREG(s.st_mode) and s.st_nlink > 1 and (s.st_dev, s.st_ino) in links:
                os.link(links[(s.st_dev, s.st_ino)], b)
                continue
            if stat.S_ISREG(s.st_mode):
                shutil.copyfile(a, b, follow_symlinks=False)
                links[(s.st_dev, s.st_ino)] = b
            elif stat.S_ISLNK(s.st_mode):
                os.symlink(os.readlink(a), b)
            else:
                os.mknod(b, s.st_mode, s.st_rdev)
            finish(a, b, s)
    pending.append((Path(source), Path(target), Path(source).lstat()))
    # Directories last, deepest first, so adding entries does not move their times.
    for a, b, s in reversed(pending):
        finish(a, b, s)


def finish(a, b, s):
    for name, value in xattrs(a).items():
        os.setxattr(b, name, bytes.fromhex(value), follow_symlinks=False)
    os.chown(b, s.st_uid, s.st_gid, follow_symlinks=False)
    if not stat.S_ISLNK(s.st_mode):
        os.chmod(b, stat.S_IMODE(s.st_mode))
    os.utime(b, ns=(s.st_atime_ns, s.st_mtime_ns), follow_symlinks=False)


def manager_restart(r, label):
    run = subprocess.run(['rc-service', 'waydroid-container', 'restart'], capture_output=True, text=True, timeout=120)
    r[label] = dict(returncode=run.returncode, output=(run.stdout + run.stderr)[-500:])
    assert run.returncode == 0, r[label]
    deadline = time.monotonic() + 60
    while subprocess.run(['rc-service', 'waydroid-container', 'status'], capture_output=True, timeout=20).returncode != 0:
        assert time.monotonic() < deadline, 'container manager did not come back'
        time.sleep(1)
    # Its socket is ready a little after the service reports started.
    time.sleep(5)


def container_stopped():
    # `waydroid status` prints no container line while the session is
    # stopped, so ask LXC directly.
    out = subprocess.run(['lxc-info', '-P', str(WAYDROID / 'lxc'), '-n', 'waydroid', '-s'],
                         capture_output=True, text=True, timeout=30).stdout
    return out.split(':', 1)[-1].strip() == 'STOPPED'


def mounted(path):
    return any(str(path) in line for line in Path('/proc/self/mounts').read_text().splitlines())


class ImageSwitch:
    def __init__(self, source=None, expected=None):
        """`source` holds system.img and vendor.img; `expected` maps each to its SHA-256.
        Without them only Android's data is set aside (a snapshot)."""
        self.source = Path(source) if source is not None else None
        self.expected, self.r = expected, {}
        self.config = self.properties = None
        self.data_moved = self.images_copied = self.config_changed = False

    def switch(self):
        r = self.r
        assert os.geteuid() == 0 and container_stopped()
        assert not IMAGES.exists() and not ORIGINAL.exists() and not mounted(IMAGES)
        assert DATA.is_dir() and not DATA.is_symlink()
        self.config, self.properties = CONFIG.read_bytes(), PROPERTIES.read_bytes()
        self.config_stat, self.properties_stat = CONFIG.stat(), PROPERTIES.stat()
        lines = self.config.decode().splitlines(keepends=True)
        r['official_images'] = {n: digest(OFFICIAL / n) for n in NAMES}
        if self.source is None:
            # A snapshot works with whichever images Waydroid uses (the
            # official ones, or Tarot's package once installed).
            r['images_path'] = [line.strip() for line in lines if line.strip().startswith('images_path')]
            self.move_data()
            r['snapshot'] = True
            return r
        # Whichever images Waydroid uses now (the official ones, or an installed
        # package's); the original configuration bytes come back on restore.
        hits = [i for i, line in enumerate(lines) if line.strip().startswith('images_path')]
        assert len(hits) == 1, 'no single images_path line'
        r['images_path_before'] = lines[hits[0]].strip()
        # 1. Our images.
        os.mkdir(IMAGES, 0o755)
        self.images_copied = True
        for n in NAMES:
            assert digest(self.source / n) == self.expected[n], n
            shutil.copyfile(self.source / n, IMAGES / n)
            os.chown(IMAGES / n, 0, 0)
            os.chmod(IMAGES / n, 0o644)
            assert digest(IMAGES / n) == self.expected[n], n
        r['images'] = dict(self.expected)
        self.move_data()
        # 3. Waydroid reads our images from now on.
        lines[hits[0]] = 'images_path = %s\n' % IMAGES
        replace(CONFIG, ''.join(lines).encode(), self.config_stat)
        self.config_changed = True
        manager_restart(r, 'manager_restart_switch')
        r['switched'] = True
        return r

    def move_data(self):
        """2. Android's data: original aside, a copy in its place."""
        r = self.r
        started = time.monotonic()
        self.manifest = tree(DATA)
        r['data_entries'] = len(self.manifest)
        r['data_bytes'] = sum(v.get('size', 0) for v in self.manifest.values())
        r['data_xattr_entries'] = sum(1 for v in self.manifest.values() if v['xattrs'])
        os.rename(DATA, ORIGINAL)
        self.data_moved = True
        copy_tree(ORIGINAL, DATA)
        assert tree(DATA) == self.manifest, 'working copy differs from the original'
        r['data_copy_seconds'] = round(time.monotonic() - started, 1)

    def restore(self):
        """Safe to call after a partial switch; undoes only what was done."""
        r = self.r
        if self.config is None:
            # switch() refused before changing anything.
            r['restored'] = r['nothing_changed'] = True
            return r
        if not container_stopped():
            # A run that failed part way can leave Android up; stop it so its
            # images and data are released before they are swapped back.
            subprocess.run(['waydroid', 'container', 'stop'], capture_output=True, timeout=120)
            r['container_stopped_by_restore'] = True
        assert container_stopped(), 'Waydroid container still running'
        if self.config_changed:
            replace(CONFIG, self.config, self.config_stat)
            replace(PROPERTIES, self.properties, self.properties_stat)
            manager_restart(r, 'manager_restart_restore')
        elif PROPERTIES.read_bytes() != self.properties:
            # Waydroid regenerates its properties when a session starts.
            replace(PROPERTIES, self.properties, self.properties_stat)
            r['properties_rewritten_by_waydroid'] = True
        r['config_restored'] = CONFIG.read_bytes() == self.config
        assert not mounted(IMAGES), 'our images are still mounted'
        if self.data_moved:
            assert ORIGINAL.is_dir() and not ORIGINAL.is_symlink()
            # The copy Android used goes; the untouched original returns.
            if DATA.exists():
                assert DATA.is_dir() and not DATA.is_symlink() and DATA != ORIGINAL
                shutil.rmtree(DATA)
            os.rename(ORIGINAL, DATA)
            self.data_moved = False
            r['data_restored'] = tree(DATA) == self.manifest
            assert r['data_restored'], 'original data changed'
        if self.images_copied:
            assert {p.name for p in IMAGES.iterdir()} <= set(NAMES), 'unexpected files in our image directory'
            shutil.rmtree(IMAGES)
            self.images_copied = False
        r['official_images_unchanged'] = {n: digest(OFFICIAL / n) for n in NAMES} == r['official_images']
        assert r['official_images_unchanged']
        r['properties_restored'] = PROPERTIES.read_bytes() == self.properties
        r['restored'] = r['config_restored'] and r['properties_restored'] and not IMAGES.exists() and not ORIGINAL.exists()
        return r


def replace(path, data, original):
    temporary = path.with_name('.%s.tarot' % path.name)
    with open(temporary, 'wb') as stream:
        stream.write(data)
        stream.flush()
        os.fsync(stream.fileno())
    os.chown(temporary, original.st_uid, original.st_gid)
    os.chmod(temporary, stat.S_IMODE(original.st_mode))
    os.replace(temporary, path)

