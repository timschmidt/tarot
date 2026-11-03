#!/usr/bin/env python3
"""Wi-Fi watchdog for the "connected but no traffic" failure (run detached as root).

Every 15 s: if NetworkManager reports wlan0 connected (state 100) but the
default gateway does not answer a ping, count a strike; three strikes in a
row (45 s) is an incident. On an incident it records the evidence to disk at
once, then tries recoveries from mildest to strongest, checking the gateway
after each, and records which one restored traffic. A heartbeat line is
written every 5 minutes. Nothing here changes saved configuration.
"""
import json, os, subprocess, sys, time
from pathlib import Path

OUT = Path(sys.argv[1]); OUT.mkdir(mode=0o755, exist_ok=True)
# Leave the SSH login's cgroup: elogind counts a session with no TTY as never
# idle while it has processes, which would keep the phone from sleeping.
Path('/sys/fs/cgroup/cgroup.procs').write_text(str(os.getpid()))


def sh(*a, timeout=30):
    try:
        p = subprocess.run(a, capture_output=True, text=True, timeout=timeout)
        return (p.stdout + p.stderr).strip()
    except Exception as e:
        return '%s: %s' % (type(e).__name__, e)


def connected():
    return sh('nmcli', '-g', 'GENERAL.STATE', 'device', 'show', 'wlan0').startswith('100')


def gateway():
    for line in sh('ip', 'route', 'show', 'default').splitlines():
        parts = line.split()
        if 'via' in parts and 'wlan0' in parts:
            return parts[parts.index('via') + 1]


def reachable(gw):
    return gw is not None and subprocess.run(['ping', '-c', '1', '-W', '2', gw],
                                             capture_output=True, timeout=10).returncode == 0


def counters():
    base = Path('/sys/class/net/wlan0/statistics')
    return {n: int((base / n).read_text()) for n in ('rx_packets', 'tx_packets', 'rx_errors', 'tx_errors', 'tx_dropped')
            if (base / n).exists()}


def log(line):
    with open(OUT / 'watch.log', 'a') as f:
        f.write(time.strftime('%Y-%m-%d %H:%M:%S ') + line + '\n')


def evidence(folder, gw):
    folder.mkdir(mode=0o755)
    c1 = counters()
    rows = dict(
        time=time.strftime('%Y-%m-%d %H:%M:%S %z'), uptime=sh('cat', '/proc/uptime'), gateway=gw,
        nm_device=sh('nmcli', '-f', 'GENERAL,WIFI-PROPERTIES,AP,IP4', 'device', 'show', 'wlan0'),
        iw_link=sh('iw', 'dev', 'wlan0', 'link'), iw_station=sh('iw', 'dev', 'wlan0', 'station', 'dump'),
        power_save=sh('iw', 'dev', 'wlan0', 'get', 'power_save'), wireless=sh('cat', '/proc/net/wireless'),
        neigh=sh('ip', 'neigh', 'show', 'dev', 'wlan0'), route=sh('ip', 'route'), addr=sh('ip', 'addr', 'show', 'wlan0'),
        arping=sh('arping', '-I', 'wlan0', '-c', '3', '-w', '4', gw or '0.0.0.0', timeout=10),
        ping=sh('ping', '-c', '3', '-W', '2', gw or '0.0.0.0', timeout=15),
        scan=sh('nmcli', '-f', 'BSSID,CHAN,FREQ,SIGNAL,IN-USE', 'dev', 'wifi', 'list', '--rescan', 'no'),
        counters_first=c1)
    time.sleep(10)
    rows['counters_10s_later'] = counters()
    (folder / 'state.json').write_text(json.dumps(rows, indent=1))
    (folder / 'dmesg.txt').write_text(sh('dmesg', timeout=30)[-60000:])
    (folder / 'logread.txt').write_text(sh('logread', timeout=30)[-400000:])


def recover(folder, gw):
    steps = [('wait_60s', []),
             ('flush_neighbours', [['ip', 'neigh', 'flush', 'dev', 'wlan0']]),
             ('reconnect', [['nmcli', 'device', 'disconnect', 'wlan0'], ['nmcli', '--wait', '60', 'device', 'connect', 'wlan0']]),
             ('radio_toggle', [['nmcli', 'radio', 'wifi', 'off'], ['sleep', '3'], ['nmcli', 'radio', 'wifi', 'on']])]
    tried = []
    for name, commands in steps:
        outputs = [sh(*c, timeout=90) for c in commands]
        started = time.monotonic(); ok = False
        while time.monotonic() - started < 60:
            if connected() and reachable(gateway()):
                ok = True; break
            time.sleep(5)
        tried.append(dict(step=name, outputs=outputs, restored=ok, seconds=round(time.monotonic() - started, 1)))
        (folder / 'recovery.json').write_text(json.dumps(tried, indent=1))
        if ok:
            return name
    sh('nmcli', 'radio', 'wifi', 'on')
    return None


def follow(name, command):
    # BusyBox's syslog is a small in-memory ring (seconds of NetworkManager
    # output), and the kernel ring rolls over too: keep both on disk, and the
    # nl80211 events, so an incident's lead-up survives.
    stream = open(OUT / name, 'a')
    return subprocess.Popen(command, stdout=stream, stderr=subprocess.STDOUT)


followers = [follow('syslog.log', ['logread', '-f']), follow('kernel.log', ['dmesg', '-w', '-T']),
             follow('iw-event.log', ['iw', 'event', '-t', '-f'])]
strikes, checks, failures, last_beat = 0, 0, 0, time.monotonic()
log('started pid %d' % os.getpid())
while True:
    try:
        if connected():
            gw = gateway(); checks += 1
            if reachable(gw):
                strikes = 0
            else:
                strikes += 1; failures += 1
                log('strike %d: gateway %s not answering while connected' % (strikes, gw))
                if strikes >= 3:
                    folder = OUT / time.strftime('incident-%Y%m%d-%H%M%S')
                    evidence(folder, gw)
                    fixed = recover(folder, gw)
                    log('incident %s recorded; restored by %s' % (folder.name, fixed))
                    strikes = 0
        else:
            strikes = 0
        for i, f in enumerate(followers):
            if f.poll() is not None:
                name, command = [('syslog.log', ['logread', '-f']), ('kernel.log', ['dmesg', '-w', '-T']),
                                 ('iw-event.log', ['iw', 'event', '-t', '-f'])][i]
                log('restarting %s follower' % name)
                followers[i] = follow(name, command)
        for i, name in enumerate(('syslog.log', 'kernel.log', 'iw-event.log')):
            path = OUT / name
            if path.exists() and path.stat().st_size > 50 * 1024 * 1024:
                path.replace(OUT / (name + '.1'))
                followers[i].terminate()  # restarted on the next pass, into a new file
        if time.monotonic() - last_beat > 300:
            log('heartbeat: %d checks, %d failed pings, connected=%s, power_save=%s' % (
                checks, failures, connected(), sh('iw', 'dev', 'wlan0', 'get', 'power_save')))
            last_beat = time.monotonic()
    except Exception as e:
        log('error %s: %s' % (type(e).__name__, e))
    time.sleep(15)
