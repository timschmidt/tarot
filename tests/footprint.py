"""What Tarot's programs use: memory, open files, threads, CPU time. Reads /proc only.

The proportional share (PSS), and what counts as private, also move when other programs map
the same files, such as a second Tarot of another test. For a trend, take what belongs to
no file, and what is shared with clients through memory."""
from pathlib import Path
import os
import time


def text(path):
    try:
        return path.read_text()
    except OSError:
        return ''


def parent(pid):
    fields = text(Path(f'/proc/{pid}/stat')).rpartition(')')[2].split()
    return int(fields[1]) if fields else 0


def family(root):
    """The compositor and everything it started, by pid."""
    found, parents = {root}, {int(entry): parent(entry) for entry in os.listdir('/proc') if entry.isdigit()}
    while True:
        more = {pid for pid, above in parents.items() if above in found and pid not in found}
        if not more:
            return found
        found |= more


def cpu_ns(pid):
    """Time on a CPU, of all threads that are alive."""
    return sum(int(text(task/'schedstat').split()[0]) for task in Path(f'/proc/{pid}/task').glob('*')
               if text(task/'schedstat'))


def wakeups(pid):
    """How often each thread went to sleep, and so how often it woke up. Without the many
    that draw in software where there is no GPU."""
    found = {}
    for task in Path(f'/proc/{pid}/task').glob('*'):
        name = text(task/'comm').strip()
        for line in text(task/'status').splitlines():
            if line.startswith('voluntary_ctxt_switches') and not name.startswith('llvmpipe'):
                found[f'{name}:{task.name}'] = int(line.split()[1])
    return found


def processes(root, extra=()):
    """Tarot's own programs below the compositor, and any others named by pid: pid to name."""
    named = {}
    for pid in family(root) | set(extra):
        command = text(Path(f'/proc/{pid}/cmdline')).split('\0')
        name = Path(command[0]).name
        if name == 'tarot-apps' and len(command) > 1:
            name = 'tarot-'+command[1]
        if name.startswith('tarot') or pid in extra:
            named[pid] = name
    return named


def sample(pid):
    rollup = {}
    for line in text(Path(f'/proc/{pid}/smaps_rollup')).splitlines()[1:]:
        name, value = line.split(':', 1)
        rollup[name] = int(value.split()[0])
    if not rollup:
        return None
    count = lambda folder: len(os.listdir(f'/proc/{pid}/{folder}'))
    return dict(pss_kib=rollup['Pss'], own_kib=rollup['Pss_Anon']+rollup.get('SwapPss', 0), shared_kib=rollup['Pss_Shmem'],
                files=count('fd'), threads=count('task'))


def activity(pids, seconds):
    """CPU share in percent of one core, and wake-ups a second, over a time; also of the
    threads that wake up at all often, since one thread's loop hides in a sum."""
    before, started = {pid: (cpu_ns(pid), wakeups(pid)) for pid in pids}, time.monotonic()
    time.sleep(seconds)
    passed, found = time.monotonic()-started, {}
    for pid, name in pids.items():
        woken = {thread: (count-before[pid][1].get(thread, 0))/passed for thread, count in wakeups(pid).items()}
        found[name] = dict(cpu_percent=round((cpu_ns(pid)-before[pid][0])/passed/1e7, 3),
                           wakeups_per_second=round(sum(woken.values()), 2),
                           threads={thread: round(rate, 2) for thread, rate in woken.items() if rate >= .1})
    return found
