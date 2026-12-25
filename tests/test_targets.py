"""What the build scripts choose for a device profile. Nothing is compiled: a stand-in
cargo says how it was called.

    python3 -m unittest tests/test_targets.py
"""
import os
from pathlib import Path
import subprocess
import tempfile
import tomllib
import unittest

REPO = Path(__file__).resolve().parent.parent
FAKE = '#!/bin/sh\necho "$@"\nenv | grep "^TAROT_\\|^CC_\\|^PKG_"\n'


class Targets(unittest.TestCase):
    def run_script(self, name, device=None, **more):
        with tempfile.TemporaryDirectory() as folder:
            for program in ('cargo', 'podman'):
                path = Path(folder)/program
                path.write_text(FAKE)
                path.chmod(0o755)
            env = {key: value for key, value in os.environ.items() if not key.startswith(('TAROT_', 'CC_', 'PKG_'))}
            env.update(more, PATH=f'{folder}:{env["PATH"]}')
            if device:
                env['TAROT_DEVICE'] = str(device)
            return subprocess.run(['sh', REPO/'scripts'/name], env=env, capture_output=True, text=True)

    def test_without_a_device_everything_is_as_before(self):
        done = self.run_script('build-phone.sh')
        lines = done.stdout.splitlines()
        self.assertEqual(lines[0], 'build --target aarch64-unknown-linux-musl --workspace --features drm --bins')
        self.assertIn(f'TAROT_SYSROOT={REPO}/target/phone-sysroot', lines)
        self.assertIn(f'CC_aarch64_unknown_linux_musl={REPO}/scripts/aarch64-cc.sh', lines)

    def test_every_packaged_profile_can_be_built_for(self):
        for path in (REPO/'packaging/devices').glob('*.toml'):
            arch = tomllib.loads(path.read_text())['build']['architecture']
            done = self.run_script('build-phone.sh', path.stem)
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertIn(f'--target {arch}-unknown-linux-musl', done.stdout)

    def test_another_architecture_has_its_own_target_and_sdk(self):
        done = self.run_script('build-phone.sh', REPO/'tests/devices/lg-madai.toml')
        self.assertIn('--target armv7-unknown-linux-musleabihf', done.stdout)
        self.assertIn('TAROT_CLANG_TARGET=armv7-unknown-linux-musleabihf', done.stdout)
        self.assertIn(f'TAROT_SYSROOT={REPO}/target/phone-sysroot-armv7', done.stdout)
        self.assertIn('CC_armv7_unknown_linux_musleabihf=', done.stdout)

    def test_what_cannot_be_built_is_refused_in_words(self):
        for script, device, words in (('build-phone.sh', 'no-such-phone', 'unihertz-jellystar'),
                                      ('build-package.sh', REPO/'tests/devices/hp-pre3.toml', 'only for AArch64')):
            done = self.run_script(script, device)
            self.assertNotEqual(done.returncode, 0)
            self.assertIn(words, done.stderr)


if __name__ == '__main__':
    unittest.main()
