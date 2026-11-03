"""An Android app launched from Tarot's catalog through Waydroid becomes one card.

Requires the Waydroid container manager running with its session stopped, and
the app's exported desktop entry in the catalog, so the launch also exercises
Waydroid's lazy session start. The first window can be Android's boot screen,
so the cards are read once Android reports the app's own task. Records the new cards, Android's task list
before and after Tarot closes the card, and always stops the Waydroid session
again as the session user.
"""
import json
import os
import re
import subprocess
import time
from pathlib import Path
from dialog_button import locate
from notification_replay import await_value
from phone_gesture_replay import request
from phone_touch_keyboard import Keyboard

PACKAGE = 'org.fdroid.fdroid'
ENTRY = 'waydroid.' + PACKAGE + '.desktop'


def text_input(r, socket, tap, capture, directory, waydroid, screen=None):
    """Type into an Android field with Tarot's keyboard in key-event mode.

    Waydroid has no text-input protocol, so Tarot's keyboard is opened by hand
    and sends key events. Android's own keyboard, which Waydroid would show as a
    separate card, is disabled for the run (show_ime_with_hard_keyboard alone
    does not stop it) and its enabled set is restored.
    """
    def word(label, text, vertical=(.07, .97), alternatives=()):
        capture(label)
        target = locate(directory / (label + '.png'), text, vertical=vertical, scale=1, alternatives=alternatives)
        r.setdefault('text_targets', []).append(dict(label=label, word=target['word'], point=target['point']))
        tap(target['point'][0] / 2, target['point'][1] / 2)
        return target

    def shell(*command):
        return waydroid('shell', '--', *command, user=False, timeout=30)

    def observe(label):
        time.sleep(4)
        capture(label)
        ime = [line.strip() for line in shell('dumpsys', 'input_method').splitlines() if 'mInputShown' in line]
        status = request(socket, 'status')
        return dict(tarot_keyboard=status['keyboard_visible'], cards=len(status['cards']),
                    android_ime_shown=any('mInputShown=true' in line for line in ime))

    enabled = [line.strip() for line in shell('ime', 'list', '-s').splitlines() if line.strip()]
    default = shell('settings', 'get', 'secure', 'default_input_method').strip()
    r['android_imes_before'] = dict(enabled=enabled, default=default)
    try:
        for ime in enabled:
            shell('ime', 'disable', ime)
        r['android_imes_disabled'] = [line.strip() for line in shell('ime', 'list', '-s').splitlines() if line.strip()]
        word('waydroid-search-tab', 'Search', vertical=(.8, .97))
        time.sleep(3)
        word('waydroid-search-field', 'Search...', vertical=(.08, .25), alternatives=('Search…', 'Search..'))
        r['field_focused'] = observe('waydroid-field-focused')
        def sample():
            status = request(socket, 'status')
            return dict(at=round(time.monotonic() - started, 2), view=status['view'],
                        keyboard_visible=status['keyboard_visible'], keyboard_owner=status['keyboard_owner'],
                        cards=[(c['id'], c['title'], c['app_id']) for c in status['cards']])
        started = time.monotonic()
        r['before_keyboard'] = sample()
        word('waydroid-keyboard-button', 'Keyboard', vertical=(.94, 1.0))
        timeline = []
        for _ in range(16):
            timeline.append(sample())
            time.sleep(.25)
        r['keyboard_timeline'] = timeline
        # Android's view of the same second: relaunches, configuration and
        # focus changes explain a window Waydroid drops and recreates.
        log = shell('logcat', '-d', '-v', 'time', '-t', '800')
        pattern = re.compile(r'Relaunch|onConfigurationChanged|Config changes|config|keyboard|Keyboard|'
                             r'setFocusedTask|Focus|Destroy|Displayed|InputReader|InputManager|waydroid', re.I)
        r['android_log_after_keyboard'] = [line for line in log.splitlines() if pattern.search(line)][-160:]
        r['tarot_keyboard_opened'] = bool(await_value(lambda: request(socket, 'status')['keyboard_visible'], bool, seconds=10))
        capture('waydroid-keyboard-open')
        status = request(socket, 'status')
        r['keyboard_owner'] = status['keyboard_owner']
        r['view_at_keyboard'] = status['view']
        Keyboard(tap).type_ascii('fdroid')
        r['after_typing'] = observe('waydroid-typed')
        status = request(socket, 'status')
        r['geometry_with_keyboard'] = [g for g in status['native_geometry'] if g['id'] == status['view'].get('App')]
        try:
            locate(directory / 'waydroid-typed.png', 'fdroid', vertical=(.07, .4), scale=1)
            r['typed_text_visible'] = True
        except AssertionError:
            r['typed_text_visible'] = False
        if screen is not None and r['typed_text_visible']:
            # Back from the gesture strip: a right-to-left swipe sends KEY_BACK
            # to the Waydroid task. Android first hides nothing (its keyboard is
            # disabled), so Back leaves the search and the typed text goes.
            request(socket, 'status')
            screen.down(300, 702)
            for x in range(280, 159, -20):
                screen.move(x, 702)
            screen.up()
            time.sleep(3)
            capture('waydroid-after-back')
            try:
                locate(directory / 'waydroid-after-back.png', 'fdroid', vertical=(.07, .4), scale=1)
                r['back_left_search'] = False
            except AssertionError:
                r['back_left_search'] = True
            status = request(socket, 'status')
            r['back_kept_card'] = isinstance(status['view'], dict) and any(
                c['id'] == status['view']['App'] and c['app_id'].startswith('waydroid.') for c in status['cards'])
    finally:
        for ime in enabled:
            shell('ime', 'enable', ime)
        if default not in ('null', ''):
            shell('ime', 'set', default)
        after = [line.strip() for line in shell('ime', 'list', '-s').splitlines() if line.strip()]
        r['android_imes_restored'] = (sorted(after) == sorted(enabled)
                                      and shell('settings', 'get', 'secure', 'default_input_method').strip() == default)


MUSIC = 'org.fossify.musicplayer'
TONE = '/sdcard/Music/tarot-quiet-tone.wav'


def audio_state(socket, env):
    """Android's PulseAudio stream as the host sees it, and Tarot's inhibitor."""
    out = subprocess.run(['pactl', 'list', 'short', 'sink-inputs'], capture_output=True, text=True,
                         timeout=10, env=env, user=10000, group=10000).stdout
    status = request(socket, 'status')
    return dict(sink_inputs=len([l for l in out.splitlines() if l.strip()]),
                playback=status['audio']['activity']['playback'],
                inhibitor_held=status['audio_inhibition']['held'])


def android_audio(r, socket, waydroid, files, env, capture=None, screen=None, directory=None):
    """Play a near-silent tone in an Android music app; record what the host sees.

    Fills `r` step by step, so a failure keeps what happened before it.
    """
    apk, tone = files[:2]
    shell = lambda *c, **k: waydroid('shell', '--', *c, user=False, **k)
    # Through Android's own package manager: copy the verified APK in, install.
    copied = subprocess.run(['waydroid', 'shell', '--', 'sh', '-c', 'cat > /data/local/tmp/tarot-music.apk'],
                            input=Path(apk).read_bytes(), capture_output=True, timeout=120)
    r['apk_copied'] = copied.returncode
    r['install'] = shell('pm', 'install', '-r', '/data/local/tmp/tarot-music.apk', timeout=180).strip()[-200:]
    shell('rm', '-f', '/data/local/tmp/tarot-music.apk')
    assert MUSIC in shell('pm', 'list', 'packages', MUSIC), 'music app not installed'
    # "No items found" means the app cannot read storage; record each grant.
    r['grants'] = {}
    for permission in ['android.permission.READ_MEDIA_AUDIO', 'android.permission.READ_EXTERNAL_STORAGE',
                       'android.permission.POST_NOTIFICATIONS']:
        out = subprocess.run(['waydroid', 'shell', '--', 'pm', 'grant', MUSIC, permission],
                             capture_output=True, text=True, timeout=30)
        r['grants'][permission.rsplit('.', 1)[1]] = out.returncode == 0 and not out.stderr.strip()
    for op in ['READ_EXTERNAL_STORAGE', 'READ_MEDIA_AUDIO', 'MANAGE_EXTERNAL_STORAGE']:
        out = subprocess.run(['waydroid', 'shell', '--', 'appops', 'set', MUSIC, op, 'allow'],
                             capture_output=True, text=True, timeout=30)
        r['grants']['appop_' + op] = out.returncode == 0 and not out.stderr.strip()
    data = Path(tone).read_bytes()
    subprocess.run(['waydroid', 'shell', '--', 'sh', '-c', 'mkdir -p /sdcard/Music && cat > ' + TONE],
                   input=data, capture_output=True, timeout=120)
    r['tone_bytes_android'] = shell('stat', '-c', '%s', TONE).strip()
    r['before_play'] = audio_state(socket, env)
    # Open the app once so any first-run setup happens before the play request.
    r['first_open'] = waydroid('app', 'launch', MUSIC, user=True, timeout=60).strip()[-200:]
    time.sleep(8)
    if capture:
        capture('android-audio-first-open')
    def players():
        out = shell('dumpsys', 'audio', timeout=30)
        return [l.strip() for l in out.splitlines() if 'AudioPlaybackConfiguration' in l and 'state:started' in l][:6]

    def attempt(label, uri):
        r[label] = shell('am', 'start', '-a', 'android.intent.action.VIEW', '-t', 'audio/wav',
                         '-d', uri, '-p', MUSIC).strip()[-200:]
        try:
            return await_value(lambda: audio_state(socket, env),
                               lambda a: a['playback'] > 0 and a['inhibitor_held'], seconds=20)
        except AssertionError:
            if capture:
                capture('android-audio-' + label)
            r[label + '_android_players'] = players()
            return None

    playing = attempt('launch_file', 'file://' + TONE)
    if playing is None:
        # Android 11+ apps often refuse file:// links; ask the media library
        # for the tone's content:// URI instead.
        shell('am', 'broadcast', '-a', 'android.intent.action.MEDIA_SCANNER_SCAN_FILE', '-d', 'file://' + TONE)
        time.sleep(5)
        rows = shell('content', 'query', '--uri', 'content://media/external/audio/media',
                     '--projection', '_id:_data', timeout=30)
        # Android reports /storage/emulated/0/..., not /sdcard/...; match the name.
        ids = re.findall(r'_id=(\d+), _data=[^,\n]*/' + re.escape(TONE.rsplit('/', 1)[1]), rows)
        r['media_ids'] = ids
        r['media_rows'] = [l for l in rows.splitlines() if 'tarot' in l][:3]
        if ids:
            playing = attempt('launch_content', 'content://media/external/audio/media/' + ids[-1])
    if playing is None and screen is not None and capture is not None:
        # Drive the app as a person would: its Tracks tab, then the tone.
        def touch(label, word, alternatives=()):
            capture(label)
            target = locate(directory / (label + '.png'), word, vertical=(.07, .97), scale=1,
                            alternatives=alternatives)
            screen.down(target['point'][0] / 2, target['point'][1] / 2)
            screen.up()
            r.setdefault('touched', []).append(dict(label=label, word=target['word']))
            time.sleep(3)
        try:
            touch('android-audio-tracks', 'Track', alternatives=('Tracks',))
            touch('android-audio-tone', 'tarot-quiet-tone', alternatives=('tarot', 'quiet', 'tone'))
            playing = await_value(lambda: audio_state(socket, env),
                                  lambda a: a['playback'] > 0 and a['inhibitor_held'], seconds=20)
        except AssertionError as error:
            r['touch_error'] = str(error)[:200]
            capture('android-audio-after-touch')
    assert playing is not None, 'no Android playback reached the host'
    r['playing'] = playing
    r['android_players'] = players()


def stop_android_audio(waydroid):
    shell = lambda *c, **k: waydroid('shell', '--', *c, user=False, **k)
    shell('am', 'force-stop', MUSIC)
    shell('rm', '-f', TONE)
    shell('pm', 'uninstall', MUSIC, timeout=60)
    return MUSIC not in shell('pm', 'list', 'packages', MUSIC)


def window_observer(waydroid, socket, capture, cards):
    """Helpers for the windowing probes: an Android shell, the app task's
    windowing mode and bounds, and a full observation (cards, geometry, screenshot)."""
    shell = lambda *c, **k: waydroid('shell', '--', *c, user=False, **k)

    def modes():
        waydroid('container', 'unfreeze', user=False, timeout=20)
        out = shell('dumpsys', 'activity', 'activities', timeout=30)
        return [l.strip()[:200] for l in out.splitlines()
                if PACKAGE in l and ('Task{' in l or 'windowingMode' in l) or 'mBounds=' in l][:10]

    def observe(label):
        time.sleep(8)
        status = request(socket, 'status')
        new = [c for c in status['cards'] if c['id'] not in cards]
        capture('windowing-' + label)
        return dict(cards=[dict(title=c.get('title'), app_id=c.get('app_id')) for c in new],
                    geometry=[g for g in status['native_geometry'] if g['id'] in [c['id'] for c in new]],
                    android=modes())

    def close_app_cards():
        for card in [c for c in request(socket, 'status')['cards'] if c['id'] not in cards]:
            request(socket, 'close', id=card['id'])
        time.sleep(8)
        return dict(android=modes())

    return shell, modes, observe, close_app_cards


def fullscreen_key_probe(waydroid, socket, capture, cards):
    """Plan stage W2, first try without a rebuilt image: one of Waydroid's own
    patches makes F11 toggle the focused app between freeform and fullscreen.
    Does a fullscreen task fill its card without a title bar, and does Android
    remember the mode for the app's next launch from Tarot? Run with Android's
    data snapshotted (phone_waydroid_image.ImageSwitch without images), since a
    remembered mode would otherwise stay with the user's F-Droid."""
    shell, modes, observe, close_app_cards = window_observer(waydroid, socket, capture, cards)
    r = dict(display=shell('wm', 'size', timeout=30).strip(), freeform=observe('freeform'))
    for label in ['f11', 'removed', 'relaunch', 'f11-again']:
        try:
            if label.startswith('f11'):
                shell('input', 'keyevent', 'KEYCODE_F11', timeout=30)
                r[label] = observe(label)
            elif label == 'removed':
                r[label] = close_app_cards()
            else:
                # The same path a person uses: Tarot's catalog entry.
                request(socket, 'launch', id=ENTRY)
                r[label] = observe(label)
        except Exception as error:
            r[label] = dict(error='%s: %s' % (type(error).__name__, str(error)[:200]))
            break
    return r


def launch_maximized_probe(waydroid, socket, capture, cards, rotate=False):
    """Plan stages W2 and W3 with our patched image. `persist.waydroid.launch_maximized`
    makes new tasks open fullscreen, also over a freeform mode Android remembers
    from earlier launches; `persist.waydroid.hide_caption` drops Android's title
    bar, which Android 13 otherwise draws on every app window of a freeform
    display, fullscreen ones included. F-Droid as first opened, then closed and
    relaunched from Tarot's catalog with both properties set. Run with Android's
    data snapshotted (phone_waydroid_image.ImageSwitch), so the properties and
    the remembered mode are thrown away afterwards."""
    shell, modes, observe, close_app_cards = window_observer(waydroid, socket, capture, cards)

    def caption():
        # The title bar is a DecorCaptionView in the app's view hierarchy.
        return 'DecorCaptionView' in shell('dumpsys', 'activity', 'top', timeout=60)

    r = dict(display=shell('wm', 'size', timeout=30).strip(), before=observe('before'))
    r['before']['caption'] = caption()
    r['properties'] = {}
    for name in ['persist.waydroid.launch_maximized', 'persist.waydroid.hide_caption']:
        shell('setprop', name, 'true', timeout=30)
        r['properties'][name] = shell('getprop', name, timeout=30).strip()
    r['removed'] = close_app_cards()
    request(socket, 'launch', id=ENTRY)
    r['maximized'] = observe('maximized')
    r['maximized']['caption'] = caption()
    r['fullscreen'] = any(PACKAGE in line and 'mode=fullscreen' in line for line in r['maximized']['android'])
    r['passed'] = (r['fullscreen'] and r['before']['caption'] and not r['maximized']['caption']
                   and set(r['properties'].values()) == {'true'})
    if rotate:
        # Problem #2: the card changes size (here by rotating the phone). Does
        # Android's fullscreen task follow it, and is the activity restarted
        # (Android logs wm_relaunch_activity for a configuration restart)?
        def relaunches():
            out = shell('logcat', '-b', 'events', '-d', timeout=60)
            return sum(1 for line in out.splitlines() if 'wm_relaunch' in line and PACKAGE in line)

        r['relaunches_before'] = relaunches()
        try:
            for pose in ['left-up', 'normal']:
                request(socket, 'rotate', orientation=pose)
                r['rotated-' + pose] = observe('rotated-' + pose)
                r['rotated-' + pose].update(display=shell('wm', 'size', timeout=30).strip(),
                                            relaunches=relaunches(), caption=caption())
        except Exception as error:
            r['rotate_error'] = '%s: %s' % (type(error).__name__, str(error)[:200])
            request(socket, 'rotate', orientation='normal')
    return r


def android_ui(waydroid, socket, capture, cards, directory, record):
    """Android taps for the keyboard probes: find an element, tap it, focus
    F-Droid's search field and report where Android's keyboard went. Elements
    come from uiautomator's dump, or else from OCR of Tarot's screenshot
    (uiautomator is killed on the phone); misses are kept in `record`."""
    shell, modes, observe, close_app_cards = window_observer(waydroid, socket, capture, cards)

    def node(label, match, word, vertical, alternatives=()):
        out = shell('sh', '-c', 'uiautomator dump /data/local/tmp/tarot-ui.xml 2>&1; '
                    'cat /data/local/tmp/tarot-ui.xml', timeout=60)
        for element in re.findall(r'<node [^>]*>', out):
            if match(element):
                x1, y1, x2, y2 = map(int, re.search(r'bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', element).groups())
                return dict(source='uiautomator', element=element[:300], point=((x1 + x2) // 2, (y1 + y2) // 2))
        record.setdefault('dump_misses', []).append(dict(label=label, head=out[:300], tail=out[-300:]))
        capture(label)
        target = locate(directory / (label + '.png'), word, vertical=vertical, scale=1, alternatives=alternatives)
        # Screenshot pixels to Android's display: the card sits at the app
        # area's origin, and the phone's scale is 2.
        area = request(socket, 'status')['app_area']
        point = (int(target['point'][0] - area['x'] * 2), int(target['point'][1] - area['y'] * 2))
        return dict(source='ocr', element=target['word'], point=point)

    def tap(point):
        shell('input', 'tap', str(point[0]), str(point[1]), timeout=30)
        time.sleep(3)

    def open_search():
        tab = node('search-tab-find', lambda e: 'text="Search"' in e or 'content-desc="Search"' in e,
                   'Search', (.75, .97))
        record['tab'] = dict(source=tab['source'], point=tab['point'])
        tap(tab['point'])

    def focus_field(label, known=None):
        # The second time the field is focused, its cursor sits against the
        # placeholder and OCR no longer reads it; the field has not moved.
        field = known or node(label + '-find', lambda e: 'EditText' in e, 'Search...', (.08, .3),
                              alternatives=('Search…', 'Search..', 'Search'))
        tap(field['point'])
        out = observe(label)
        out['field'] = dict(source=field['source'], element=field['element'], point=field['point'])
        out['ime_shown'] = any('mInputShown=true' in line
                               for line in shell('dumpsys', 'input_method', timeout=30).splitlines())
        out['all_cards'] = [(c.get('title'), c.get('app_id')) for c in request(socket, 'status')['cards']]
        out['ime_card'] = any('InputMethod' in str(c) for c in out['all_cards'])
        return out

    def hide_keyboard():
        shell('input', 'keyevent', 'KEYCODE_BACK', timeout=30)
        time.sleep(3)

    return shell, open_search, focus_field, hide_keyboard


def android_keyboard_probe(waydroid, socket, capture, cards, directory=None):
    """Plan stage W4 (#4a) with our patched image. After the W2/W3 relaunch
    (fullscreen, no title bar), F-Droid's search field is focused twice: first
    as Waydroid ships, where Android's keyboard gets a window (a card) of its
    own, then with `persist.waydroid.ime_in_task`, where the composer draws it
    inside the focused task's window. Android's data is snapshotted as for W2."""
    # The rotation step (#2) runs first, so one run covers W2 to W4.
    r = launch_maximized_probe(waydroid, socket, capture, cards, rotate=True)
    keyboard = r['keyboard'] = {}
    shell, open_search, focus_field, hide_keyboard = android_ui(waydroid, socket, capture, cards, directory, keyboard)
    try:
        open_search()
        keyboard['separate'] = focus_field('ime-separate')
        hide_keyboard()
        shell('setprop', 'persist.waydroid.ime_in_task', 'true', timeout=30)
        keyboard['property'] = shell('getprop', 'persist.waydroid.ime_in_task', timeout=30).strip()
        keyboard['in_task'] = focus_field('ime-in-task', known=keyboard['separate']['field'])
        hide_keyboard()
        keyboard['after'] = dict(cards=[(c.get('title'), c.get('app_id')) for c in request(socket, 'status')['cards']])
        keyboard['passed'] = (keyboard['in_task']['ime_shown'] and not keyboard['in_task']['ime_card']
                              and keyboard['property'] == 'true')
    except Exception as error:
        keyboard['error'] = '%s: %s' % (type(error).__name__, str(error)[:300])
        keyboard['passed'] = False
    return r


PROPERTIES = ['persist.waydroid.launch_maximized', 'persist.waydroid.hide_caption', 'persist.waydroid.ime_in_task']


def image_defaults_probe(waydroid, socket, capture, cards, directory=None):
    """The image as packaged for Tarot: the three properties are on by default
    in its build, so with nothing set by the test, F-Droid's first launch from
    Tarot (at the start of the replay) is fullscreen without a title bar, even
    though the user's data remembers it freeform, and focusing a field keeps
    Android's keyboard inside F-Droid's card."""
    shell, modes, observe, close_app_cards = window_observer(waydroid, socket, capture, cards)
    r = dict(display=shell('wm', 'size', timeout=30).strip(),
             properties={name: shell('getprop', name, timeout=30).strip() for name in PROPERTIES})
    r['first'] = observe('defaults-first')
    r['first']['caption'] = 'DecorCaptionView' in shell('dumpsys', 'activity', 'top', timeout=60)
    r['fullscreen'] = any(PACKAGE in line and 'mode=fullscreen' in line for line in r['first']['android'])
    keyboard = r['keyboard'] = {}
    shell, open_search, focus_field, hide_keyboard = android_ui(waydroid, socket, capture, cards, directory, keyboard)
    try:
        open_search()
        keyboard['in_task'] = focus_field('defaults-ime')
        hide_keyboard()
        keyboard['passed'] = keyboard['in_task']['ime_shown'] and not keyboard['in_task']['ime_card']
    except Exception as error:
        keyboard['error'] = '%s: %s' % (type(error).__name__, str(error)[:300])
        keyboard['passed'] = False
    r['passed'] = (set(r['properties'].values()) == {'true'} and r['fullscreen']
                   and not r['first']['caption'] and keyboard['passed'])
    return r


def host_keyboard_probe(waydroid, socket, capture, cards, directory=None, tap=None):
    """W4 revised: Tarot's trusted keyboard is Android's only keyboard. With the
    image's host-keyboard input method, tapping F-Droid's search field must open
    Tarot's keyboard for F-Droid's card (no InputMethod card, no Android keys),
    text typed on it by touch must reach the field, Backspace must delete,
    and Back must hide it, all without restarting F-Droid or resizing
    Android's display. The input method logs only lengths of the text around
    the cursor (never the text), which is how the field's content is checked."""
    shell, modes, observe, close_app_cards = window_observer(waydroid, socket, capture, cards)

    def relaunches():
        out = shell('logcat', '-b', 'events', '-d', timeout=60)
        return sum(1 for line in out.splitlines() if 'wm_relaunch' in line and PACKAGE in line)

    def android_ime():
        out = shell('dumpsys', 'input_method', timeout=30)
        method = re.search(r'mCurMethodId=(\S+)', out)
        return dict(method=method.group(1) if method else None, shown='mInputShown=true' in out)

    def lengths():
        out = shell('logcat', '-d', '-s', 'WaydroidHostInput:*', timeout=60)
        found = re.findall(r'surrounding (\d+) (\d+) (\d+)', out)
        return [int(n) for n in found[-1]] if found else None

    def tarot():
        status = request(socket, 'status')
        return dict(visible=status['keyboard_visible'], owner=status['keyboard_owner'],
                    view=status['view'], cards=[(c.get('title'), c.get('app_id')) for c in status['cards']])

    r = dict(display=shell('wm', 'size', timeout=30).strip(),
             property=shell('getprop', 'persist.waydroid.host_keyboard', timeout=30).strip(),
             enabled=[l.strip() for l in shell('ime', 'list', '-s', timeout=30).splitlines() if l.strip()],
             default=shell('settings', 'get', 'secure', 'default_input_method', timeout=30).strip())
    r['relaunches_before'] = relaunches()
    keyboard = r['keyboard'] = {}
    shell, open_search, focus_field, hide_keyboard = android_ui(waydroid, socket, capture, cards, directory, keyboard)
    try:
        open_search()
        keyboard['focused'] = focus_field('host-focused')
        keyboard['focused']['android_ime'] = android_ime()
        keyboard['focused']['tarot'] = await_value(tarot, lambda t: t['visible'], seconds=10)
        keyboard['focused']['display'] = shell('wm', 'size', timeout=30).strip()
        capture('host-keyboard-open')
        Keyboard(tap).type_ascii('fdroid')
        time.sleep(2)
        keyboard['typed_lengths'] = lengths()
        capture('host-typed')
        try:
            locate(directory / 'host-typed.png', 'fdroid', vertical=(.05, .4), scale=1)
            keyboard['typed_visible'] = True
        except AssertionError:
            keyboard['typed_visible'] = False
        Keyboard(tap).backspace()
        time.sleep(2)
        keyboard['backspace_lengths'] = lengths()
        Keyboard(tap).enter()
        time.sleep(4)
        capture('host-entered')
        keyboard['after_enter'] = dict(android_ime=android_ime(), tarot=tarot())
        hide_keyboard()
        keyboard['after_back'] = dict(android_ime=android_ime(),
                                      tarot=await_value(tarot, lambda t: not t['visible'], seconds=10))
        capture('host-hidden')
    except Exception as error:
        keyboard['error'] = '%s: %s' % (type(error).__name__, str(error)[:300])
    r['relaunches_after'] = relaunches()
    r['display_after'] = shell('wm', 'size', timeout=30).strip()
    ours = 'org.waydroid.hostinput/.HostInputMethodService'
    focused = keyboard.get('focused', {})
    r['passed'] = bool(
        r['property'] == 'true' and r['enabled'] == [ours] and r['default'] == ours
        and focused.get('android_ime', {}).get('method') == ours and focused.get('android_ime', {}).get('shown')
        and not focused.get('ime_card') and focused.get('tarot', {}).get('visible')
        and keyboard.get('typed_visible') and (keyboard.get('typed_lengths') or [0])[0] == 6
        and (keyboard.get('backspace_lengths') or [0])[0] == 5
        and not keyboard.get('after_back', {}).get('tarot', {}).get('visible', True)
        and r['relaunches_after'] == r['relaunches_before']
        and r['display_after'] == r['display'] and focused.get('display') == r['display'])
    return r


FIELDS = 'org.waydroid.hostinput.textfields'


def host_keyboard_cards_probe(waydroid, socket, capture, cards, directory=None, tap=None, apk=None):
    """W4 revised, focus between cards. A test app with three fields (built in
    the image tree, installed into the snapshot of Android's data) opens its
    plain field: Tarot's keyboard must open for its card and typing must reach
    the field. Activating F-Droid's card (no focused field) must hide the
    keyboard; activating the test app's card again must bring it back, and
    typing must continue. Digits typed on the numeric pad must reach the number
    field, and letters the password field (Tarot sends no text back for hidden
    fields, so Backspace there is a key). The app logs field lengths, never text."""
    shell, modes, observe, close_app_cards = window_observer(waydroid, socket, capture, cards)

    def tarot():
        status = request(socket, 'status')
        return dict(visible=status['keyboard_visible'], owner=status['keyboard_owner'], view=status['view'],
                    cards=[(c['id'], c.get('title'), c.get('app_id')) for c in status['cards']])

    def windows():
        # The composer's window and text-input lines, to explain a card that changes.
        out = shell('logcat', '-d', '-s', 'hwcomposer:*', timeout=60)
        return [line[-160:] for line in out.splitlines()
                if any(k in line for k in ('text input', 'window', 'Window', 'task', 'Task'))][-12:]

    def field_length(name):
        out = shell('logcat', '-d', '-s', 'WaydroidTextFields:*', timeout=60)
        found = re.findall(r'field %s length (\d+)' % name, out)
        return int(found[-1]) if found else None

    def composer():
        out = shell('logcat', '-d', '-s', 'hwcomposer:*', timeout=60)
        return [line.split('text input: ', 1)[1] for line in out.splitlines() if 'text input: ' in line][-3:]

    def start(field):
        shell('am', 'start', '-n', FIELDS + '/.Main', '--es', 'field', field, timeout=60)
        time.sleep(6)

    r = {}
    copied = subprocess.run(['waydroid', 'shell', '--', 'sh', '-c', 'cat > /data/local/tmp/tarot-fields.apk'],
                            input=Path(apk).read_bytes(), capture_output=True, timeout=120)
    r['install'] = shell('pm', 'install', '-r', '/data/local/tmp/tarot-fields.apk', timeout=180).strip()[-100:]
    shell('rm', '-f', '/data/local/tmp/tarot-fields.apk')
    try:
        fdroid = next(c['id'] for c in request(socket, 'status')['cards']
                      if c['id'] not in cards and c['app_id'] == 'waydroid.' + PACKAGE)
        start('plain')
        status = request(socket, 'status')
        test = next(c['id'] for c in status['cards'] if c['app_id'] == 'waydroid.' + FIELDS)
        # A second Android app must not take the first app's card away.
        r['cards'] = dict(fdroid=fdroid, fields=test,
                          fdroid_kept=any(c['id'] == fdroid for c in status['cards']))
        r['plain'] = dict(tarot=await_value(tarot, lambda t: t['visible'], seconds=10), composer=composer())
        capture('cards-plain')
        Keyboard(tap).type_ascii('ab')
        time.sleep(2)
        r['plain']['length'] = field_length('plain')
        request(socket, 'activate', id=fdroid)
        r['on_fdroid'] = await_value(tarot, lambda t: not t['visible'], seconds=10)
        capture('cards-fdroid')
        r['before_back'] = dict(tarot=tarot(), windows=windows(), display=shell('wm', 'size', timeout=30).strip())
        request(socket, 'activate', id=test)
        time.sleep(1)
        r['just_back'] = dict(tarot=tarot(), windows=windows(), display=shell('wm', 'size', timeout=30).strip())
        # Android does not show the keyboard again by itself when its task comes
        # back; a person taps the still-focused field (the first field, below
        # the app's action bar), through Tarot as a finger would.
        area = request(socket, 'status')['app_area']
        tap(180, area['y'] + 86)
        time.sleep(2)
        r['after_tap'] = dict(
            focus=[l.strip()[:160] for l in shell('dumpsys', 'window', timeout=30).splitlines()
                   if 'mCurrentFocus' in l or 'mFocusedApp' in l][:3],
            ime=[l.strip()[:160] for l in shell('dumpsys', 'input_method', timeout=30).splitlines()
                 if 'mInputShown' in l or 'mCurFocusedWindow=' in l or 'mServedView' in l][:4])
        r['back'] = dict(tarot=await_value(tarot, lambda t: t['visible'], seconds=10), composer=composer())
        capture('cards-back')
        Keyboard(tap).type_ascii('c')
        time.sleep(2)
        r['back']['length'] = field_length('plain')
        # Move to the other fields as a person would: tap them through Tarot
        # (plain, password and number lie 50 points apart below the action bar).
        tap(180, area['y'] + 190)
        time.sleep(3)
        r['number'] = dict(tarot=await_value(tarot, lambda t: t['visible'], seconds=10), composer=composer())
        capture('cards-number')
        # Tarot's numeric pad: 1 2 3 on the top row; Hide 0 Bksp Enter at the bottom.
        tap(62, 504)
        tap(180, 504)
        time.sleep(2)
        r['number']['length'] = field_length('number')
        tap(224, 663)
        time.sleep(2)
        r['number']['after_backspace'] = field_length('number')
        tap(180, area['y'] + 139)
        time.sleep(3)
        r['password'] = dict(tarot=await_value(tarot, lambda t: t['visible'], seconds=10), composer=composer())
        capture('cards-password')
        Keyboard(tap).type_ascii('secret')
        time.sleep(2)
        r['password']['length'] = field_length('password')
        Keyboard(tap).backspace()
        time.sleep(2)
        r['password']['after_backspace'] = field_length('password')
        shell('input', 'keyevent', 'KEYCODE_BACK', timeout=30)
        r['hidden'] = await_value(tarot, lambda t: not t['visible'], seconds=10)
    except Exception as error:
        r['error'] = '%s: %s' % (type(error).__name__, str(error)[:300])
        r['at_error'] = dict(tarot=tarot(), composer=composer(), windows=windows())
        capture('cards-error')
    finally:
        for card in [c for c in request(socket, 'status').get('cards', []) if c['app_id'] == 'waydroid.' + FIELDS]:
            request(socket, 'close', id=card['id'])
        time.sleep(3)
        r['uninstall'] = shell('pm', 'uninstall', FIELDS, timeout=120).strip()
    test = r.get('cards', {}).get('fields')
    try:
        r['passed'] = bool(
            'Success' in r.get('install', '') and test is not None and r['cards']['fdroid_kept']
            and r['plain']['tarot']['owner'] == test and r['plain'].get('length') == 2
            and not r['on_fdroid']['visible']
            and r['back']['tarot']['visible'] and r['back']['tarot']['owner'] == test and r['back'].get('length') == 3
            and any('purpose 2,' in line for line in r['number']['composer'])
            and r['number'].get('length') == 2 and r['number'].get('after_backspace') == 1
            and any('purpose 8, hint 0xc0' in line for line in r['password']['composer'])
            and r['password'].get('length') == 6 and r['password'].get('after_backspace') == 5
            and not r['hidden']['visible'] and r.get('uninstall') == 'Success')
    except (KeyError, TypeError):
        r['passed'] = False
    return r


def host_well_probe(waydroid, socket, capture, cards, directory=None, env=None):
    """The host's bottom band (Tarot's notification well) with our image's
    persist.waydroid.host_insets: clearing and posting a notification moves the
    well, and with it the height of every card. Android's display must keep its
    size and no app may restart; instead the input method's band window takes
    the well's height, and F-Droid's bottom bar stays visible above the well."""
    shell, modes, observe, close_app_cards = window_observer(waydroid, socket, capture, cards)

    def relaunches():
        out = shell('logcat', '-b', 'events', '-d', timeout=60)
        return sum(1 for line in out.splitlines() if 'wm_relaunch' in line)

    def band():
        out = shell('logcat', '-d', '-s', 'WaydroidHostInput:*', timeout=60)
        found = re.findall(r'host band (\d+)', out)
        return int(found[-1]) if found else None

    def state(label):
        time.sleep(4)
        status = request(socket, 'status')
        size = shell('wm', 'size', timeout=30).strip()
        capture('well-' + label)
        return dict(area=status['app_area']['height'], display=size, band=band(), relaunches=relaunches(),
                    cards=[(c['id'], c.get('app_id')) for c in status['cards']])

    def notify():
        out = subprocess.run(['gdbus', 'call', '--session', '--dest', 'org.freedesktop.Notifications',
                              '--object-path', '/org/freedesktop/Notifications', '--method',
                              'org.freedesktop.Notifications.Notify', 'Tarot test', '0', '',
                              'Well test', 'A notification for the band test', '[]', '{}', '0'],
                             capture_output=True, text=True, timeout=30, user=10000, group=10000, env=env)
        return out.stdout.strip() or out.stderr.strip()[:200]

    r = dict(property=shell('getprop', 'persist.waydroid.host_insets', timeout=30).strip())
    r['start'] = state('start')
    request(socket, 'notification_action', action='Clear')
    r['cleared'] = state('cleared')
    r['notify'] = notify()
    r['posted'] = state('posted')
    try:
        locate(directory / 'well-posted.png', 'Discover', vertical=(.7, .95), scale=1)
        r['bottom_bar_visible'] = True
    except AssertionError:
        r['bottom_bar_visible'] = False
    request(socket, 'notification_action', action='Clear')
    r['cleared_again'] = state('cleared-again')
    steps = [r['start'], r['cleared'], r['posted'], r['cleared_again']]
    height = int(r['start']['display'].split('x')[-1]) / 2

    def expected(step):
        return int(max(0, height - step['area']) * 2)

    r['expected_bands'] = [expected(step) for step in steps]
    r['passed'] = bool(
        r['property'] == 'true'
        and len({step['display'] for step in steps}) == 1
        and len({step['relaunches'] for step in steps}) == 1
        and r['posted']['area'] < r['cleared']['area']
        and all(step['band'] in (expected(step), None if expected(step) == 0 else -1) for step in steps[1:])
        and len({tuple(step['cards']) for step in steps}) == 1
        and r['bottom_bar_visible'])
    return r


def wakelock_probe(waydroid, socket, capture, cards, apk=None, env=None, forward=False):
    """Plan item #6, measured: an Android app holds a partial wakelock (no
    audio). Does the host see any sleep block (logind inhibitors), and what
    does Waydroid's container do, with the app's window open, after its card
    closes, and after the app stops? Nothing here suspends the phone."""
    shell, modes, observe, close_app_cards = window_observer(waydroid, socket, capture, cards)

    def inhibitors():
        out = subprocess.run(['busctl', 'call', 'org.freedesktop.login1', '/org/freedesktop/login1',
                              'org.freedesktop.login1.Manager', 'ListInhibitors'],
                             capture_output=True, text=True, timeout=30)
        return (out.stdout.strip() or out.stderr.strip())[:800]

    def container():
        out = subprocess.run(['lxc-info', '-P', '/var/lib/waydroid/lxc', '-n', 'waydroid', '-s'],
                             capture_output=True, text=True, timeout=30).stdout
        return out.split(':', 1)[-1].strip()

    def held():
        # The current wake locks (not the history further down the dump).
        waydroid('container', 'unfreeze', user=False, timeout=20)
        out = shell('dumpsys', 'power', timeout=30)
        current = out.split('Wake Locks:', 1)[-1].split('Suspend Blockers:', 1)[0]
        return [line.strip()[:160] for line in current.splitlines() if 'tarot:test' in line][:3]

    def state():
        return dict(held=held(), inhibitors=inhibitors(), container=container(),
                    open_windows=shell('getprop', 'waydroid.open_windows', timeout=30).strip())

    r = dict(automatic_sleep=subprocess.run(['apk', 'info', '-e', 'tarot-automatic-sleep'],
                                            capture_output=True, text=True, timeout=30).stdout.strip())
    copied = subprocess.run(['waydroid', 'shell', '--', 'sh', '-c', 'cat > /data/local/tmp/tarot-fields.apk'],
                            input=Path(apk).read_bytes(), capture_output=True, timeout=120)
    r['install'] = shell('pm', 'install', '-r', '/data/local/tmp/tarot-fields.apk', timeout=180).strip()[-100:]
    shell('rm', '-f', '/data/local/tmp/tarot-fields.apk')
    try:
        if forward:
            # The owner's own apps may hold a wakelock while Android settles
            # (seen at start-up); begin from a host with no Waydroid block.
            started = time.monotonic()
            while '"Waydroid"' in inhibitors() and time.monotonic() - started < 90:
                time.sleep(5)
            r['settle_seconds'] = round(time.monotonic() - started, 1)
        r['before'] = state()
        shell('am', 'start', '-n', FIELDS + '/.Main', '--ei', 'wakelock', '180', timeout=60)
        time.sleep(8)
        r['with_window'] = state()
        for card in [c for c in request(socket, 'status')['cards'] if c['app_id'] == 'waydroid.' + FIELDS]:
            request(socket, 'close', id=card['id'])
        time.sleep(15)
        r['card_closed'] = state()
        shell('am', 'force-stop', FIELDS, timeout=60)
        time.sleep(15)
        r['app_stopped'] = state()
    except Exception as error:
        r['error'] = '%s: %s' % (type(error).__name__, str(error)[:300])
    finally:
        r['uninstall'] = shell('pm', 'uninstall', FIELDS, timeout=120).strip()
    # A measurement: it passes when it ran; the findings are in the record.
    r['passed'] = 'error' not in r and r.get('uninstall') == 'Success' and bool(r.get('with_window', {}).get('held'))
    if forward:
        # With our image and the patched host tool, the wakelock becomes a
        # logind sleep block named Waydroid, and goes away with the app.
        blocked = lambda step: '"Waydroid"' in r.get(step, {}).get('inhibitors', '')
        r['blocked'] = {step: blocked(step) for step in ('before', 'with_window', 'card_closed', 'app_stopped')}
        # After the card closes, Android may disable a cached app's wakelock;
        # the block then follows Android and goes, so card_closed is recorded,
        # not required. (A sleep request from the replay cannot show the block's
        # effect: polkit refuses a caller outside the active session first.)
        r['passed'] = bool(r['passed'] and not r['blocked']['before'] and r['blocked']['with_window']
                           and not r['blocked']['app_stopped'])
    return r


def available_kb():
    for line in Path('/proc/meminfo').read_text().splitlines():
        if line.startswith('MemAvailable:'):
            return int(line.split()[1])


def keep_ready_probe(waydroid, socket, capture, cards):
    """Keep Android ready (docs/WAYDROID.md) on the installed package: the
    switch starts Android with no card, an app then opens from a running
    Android (warm) and is timed against a launch from a stopped one (cold);
    switching off leaves Android running while an Android card is open and
    stops it when none is. Ends with the app's card open from the cold launch,
    as the replay expects."""
    shell, modes, observe, close_app_cards = window_observer(waydroid, socket, capture, cards)
    app_id = 'waydroid.' + PACKAGE

    def session():
        return dict(re.findall(r'^([^:\n]+):\s*(.*)$', waydroid('status'), re.M)).get('Session')

    def android():
        return request(socket, 'status')['android']

    def app_cards():
        return [dict(title=c.get('title'), app_id=c.get('app_id'))
                for c in request(socket, 'status')['cards'] if c['id'] not in cards]

    def booted():
        waydroid('container', 'unfreeze', user=False, timeout=20)
        return shell('getprop', 'sys.boot_completed', timeout=30).strip() == '1'

    def launch(label):
        started = time.monotonic()
        request(socket, 'launch', id=ENTRY)
        await_value(app_cards, lambda c: any(x['app_id'] == app_id for x in c), seconds=180)
        card = round(time.monotonic() - started, 1)
        await_value(modes, lambda m: any('Task{' in l and PACKAGE in l for l in m), seconds=180)
        result = dict(card_seconds=card, task_seconds=round(time.monotonic() - started, 1))
        time.sleep(10)
        result['cards'] = app_cards()
        capture('keep-ready-' + label)
        return result

    r = dict(initial=android())
    try:
        close_app_cards()
        waydroid('session', 'stop')
        await_value(session, lambda s: s == 'STOPPED', seconds=90)
        time.sleep(5)
        r['available_kb_stopped'] = available_kb()
        started = time.monotonic()
        request(socket, 'keep_android_ready', enabled=True)
        await_value(session, lambda s: s == 'RUNNING', seconds=120)
        r['running_seconds'] = round(time.monotonic() - started, 1)
        await_value(booted, bool, seconds=240)
        r['boot_completed_seconds'] = round(time.monotonic() - started, 1)
        time.sleep(20)
        r['cards_while_ready'] = app_cards()
        r['ready'] = android()
        r['available_kb_ready'] = available_kb()
        r['ready_cost_mb'] = round((r['available_kb_stopped'] - r['available_kb_ready']) / 1024)
        capture('keep-ready-silent')
        r['warm'] = launch('warm')
        # Off with an Android card open: saved, Android keeps running.
        request(socket, 'keep_android_ready', enabled=False)
        time.sleep(15)
        r['off_with_card'] = dict(session=session(), android=android())
        close_app_cards()
        # On while Android already runs changes nothing; off with no Android
        # card stops it.
        request(socket, 'keep_android_ready', enabled=True)
        time.sleep(5)
        started = time.monotonic()
        request(socket, 'keep_android_ready', enabled=False)
        await_value(session, lambda s: s == 'STOPPED', seconds=120)
        r['stopped_seconds'] = round(time.monotonic() - started, 1)
        r['off'] = android()
        time.sleep(5)
        r['cold'] = launch('cold')
    except Exception as error:
        r['error'] = '%s: %s' % (type(error).__name__, str(error)[:300])
    finally:
        try:
            if android()['keep_ready']:
                request(socket, 'keep_android_ready', enabled=False)
                r['switched_off_in_cleanup'] = True
            r['final'] = android()
        except Exception as error:
            r['cleanup_error'] = '%s: %s' % (type(error).__name__, str(error)[:200])
    ok = lambda a: a.get('settings_available') and a.get('settings_saved') and not a.get('settings_error')
    r['checks'] = dict(
        available=bool(r['initial'].get('available')) and not r['initial'].get('keep_ready'),
        silent=r.get('cards_while_ready') == [],
        saved_on=bool(r.get('ready', {}).get('keep_ready')) and bool(ok(r.get('ready', {}))),
        kept_with_card=r.get('off_with_card', {}).get('session') == 'RUNNING'
        and not r.get('off_with_card', {}).get('android', {}).get('keep_ready', True),
        stopped_without_card='stopped_seconds' in r,
        saved_off=r.get('final', {}).get('keep_ready') is False and bool(ok(r.get('final', {}))),
        warm_faster=bool(r.get('warm') and r.get('cold')) and r['warm']['card_seconds'] < r['cold']['card_seconds'])
    r['passed'] = 'error' not in r and all(r['checks'].values())
    return r


def keep_ready_login_probe(socket, tarot_pid):
    """A login with Keep Android ready saved on: Android starts by itself with
    no card; switching off (no Android card open) stops it again."""
    environ = dict(f.decode().split('=', 1) for f in Path('/proc', str(tarot_pid), 'environ').read_bytes().split(b'\0') if b'=' in f)
    env = dict(PATH='/usr/bin:/bin', HOME='/home/user', USER='user', LOGNAME='user',
               XDG_RUNTIME_DIR='/run/user/10000', DBUS_SESSION_BUS_ADDRESS=environ['DBUS_SESSION_BUS_ADDRESS'])

    def waydroid(*args, user=True, timeout=60):
        extra = dict(user=10000, group=10000, extra_groups=os.getgrouplist('user', 10000), env=env) if user else {}
        return subprocess.run(['waydroid', *args], capture_output=True, text=True, timeout=timeout, **extra).stdout

    def session():
        return dict(re.findall(r'^([^:\n]+):\s*(.*)$', waydroid('status'), re.M)).get('Session')

    def booted():
        waydroid('container', 'unfreeze', user=False, timeout=20)
        return waydroid('shell', '--', 'getprop', 'sys.boot_completed', user=False, timeout=30).strip() == '1'

    started = time.monotonic()
    r = dict(android=await_value(lambda: request(socket, 'status').get('android'), bool, seconds=60))
    # Hold the idle lock off (a locked session's status has no cards).
    display = request(socket, 'status')['display_settings']
    idle_restore = display['idle'] if display['idle_configurable'] else None
    if idle_restore is not None:
        request(socket, 'idle_timeouts', settings=dict(idle_restore, lock_after_seconds=1800, off_after_seconds=1800))
    try:
        await_value(session, lambda s: s == 'RUNNING', seconds=180)
        r['running_seconds'] = round(time.monotonic() - started, 1)
        await_value(booted, bool, seconds=240)
        r['boot_completed_seconds'] = round(time.monotonic() - started, 1)
        time.sleep(20)
        status = request(socket, 'status')
        r['cards'] = [dict(title=c.get('title'), app_id=c.get('app_id')) for c in status.get('cards', [])]
        r['available_kb_ready'] = available_kb()
        request(socket, 'keep_android_ready', enabled=False)
        await_value(session, lambda s: s == 'STOPPED', seconds=120)
        r['stopped_seconds'] = round(time.monotonic() - started, 1)
        r['bridge_gone'] = await_value(lambda: not Path('/sys/class/net/waydroid0').exists(), bool, seconds=90)
        r['final'] = request(socket, 'status')['android']
    except Exception as error:
        r['error'] = '%s: %s' % (type(error).__name__, str(error)[:300])
    finally:
        if session() != 'STOPPED':
            waydroid('session', 'stop')
            r['stopped_in_cleanup'] = await_value(session, lambda s: s == 'STOPPED', seconds=90) == 'STOPPED'
        if idle_restore is not None:
            request(socket, 'idle_timeouts', settings=idle_restore)
            r['idle_restored'] = True
    r['passed'] = bool('error' not in r and r['android'].get('available') and r['android'].get('keep_ready')
                       and not any((c['app_id'] or '').startswith('waydroid.') or c['app_id'] == 'Waydroid' for c in r['cards'])
                       and r['final'].get('keep_ready') is False and r['final'].get('settings_saved'))
    return r


def windowing_probe(waydroid, socket, capture, cards):
    shell, modes, observe, close_app_cards = window_observer(waydroid, socket, capture, cards)
    r = dict(freeform=dict(android=modes()))
    component = shell('cmd', 'package', 'resolve-activity', '--brief', PACKAGE).strip().splitlines()[-1]
    r['component'] = component
    for label, flags in [('existing-task', []), ('new-task', ['-f', '0x10008000'])]:
        try:
            r[label] = dict(start=shell('am', 'start', '--windowingMode', '1', *flags, '-n', component,
                                        timeout=60).strip()[-200:])
            r[label].update(observe(label))
        except Exception as error:
            r[label] = dict(error='%s: %s' % (type(error).__name__, str(error)[:200]))
    # Android reuses the existing task for both starts above. A fair test needs
    # a task created fullscreen: close the card (Android removes the task),
    # then start the app with the same option.
    try:
        r['removed'] = close_app_cards()
        r['fresh-task'] = dict(start=shell('am', 'start', '--windowingMode', '1', '-n', component,
                                           timeout=60).strip()[-200:])
        r['fresh-task'].update(observe('fresh-task'))
    except Exception as error:
        r['fresh-task'] = dict(error='%s: %s' % (type(error).__name__, str(error)[:200]))
    return r


def replay(socket, state, capture, before, directory, tap=None, screen=None, suspend=None, audio=None, windowing=False):
    """`audio` is (apk, tone) or (apk, tone, package) for the player to use."""
    global MUSIC
    if audio is not None and len(audio) > 2:
        MUSIC = audio[2]
    r = dict(passed=False, entry=ENTRY)
    idle_restore = None
    environ = dict(f.decode().split('=', 1) for f in Path('/proc', str(before['pid']), 'environ').read_bytes().split(b'\0') if b'=' in f)
    env = dict(PATH='/usr/bin:/bin', HOME='/home/user', USER='user', LOGNAME='user',
               XDG_RUNTIME_DIR='/run/user/10000', DBUS_SESSION_BUS_ADDRESS=environ['DBUS_SESSION_BUS_ADDRESS'])

    def waydroid(*args, user=True, timeout=60):
        extra = dict(user=10000, group=10000, extra_groups=os.getgrouplist('user', 10000), env=env) if user else {}
        return subprocess.run(['waydroid', *args], capture_output=True, text=True, timeout=timeout, **extra).stdout

    def status():
        return dict(re.findall(r'^([^:\n]+):\s*(.*)$', waydroid('status'), re.M))

    def bounds():
        # Android's own idea of the app task's window, to compare with the card.
        waydroid('container', 'unfreeze', user=False, timeout=20)
        out = waydroid('shell', '--', 'dumpsys', 'activity', 'activities', user=False, timeout=30)
        return [line.strip() for line in out.splitlines() if PACKAGE in line or 'mBounds=' in line][:12]

    def tasks():
        # Android freezes the container once nothing is shown; thaw it to read.
        waydroid('container', 'unfreeze', user=False, timeout=20)
        try:
            out = waydroid('shell', '--', 'dumpsys', 'activity', 'activities', user=False, timeout=30)
        except subprocess.TimeoutExpired:
            return 'timeout'
        return sorted(set(re.findall(r'Task\{\w+ #(\d+) type=(\w+) A=\d+:([\w.]+)', out)))

    def network():
        # NetworkManager keeps runtime profiles for Waydroid's bridge and veth
        # while they exist; the controller's baseline compares them.
        runtime = Path('/run/NetworkManager/system-connections')
        return dict(bridge=Path('/sys/class/net/waydroid0').exists(),
                    profiles=sorted(p.name for p in runtime.iterdir()) if runtime.is_dir() else [])

    r['network_before'] = network()
    try:
        initial = status()
        r['waydroid_before'] = initial
        assert initial.get('Session') == 'STOPPED', initial
        manager = subprocess.run(['rc-service', 'waydroid-container', 'status'], capture_output=True, text=True, timeout=20)
        r['container_manager'] = manager.stdout.strip()
        assert manager.returncode == 0, manager.stdout
        catalog = request(socket, 'applications')['applications']
        app = next(a for a in catalog if a['id'] == ENTRY)
        r['catalog_entry'] = dict(name=app['name'], icon=app['icon'])
        cards = {c['id'] for c in before['cards']}
        started = time.monotonic()
        request(socket, 'launch', id=ENTRY)
        state('waydroid-card', lambda s: len(s['cards']) > len(cards), seconds=180)
        r['first_card_seconds'] = round(time.monotonic() - started, 1)
        # The first window can be Android's boot screen; wait for the app's own task.
        boot = request(socket, 'status')
        r['boot_cards'] = [c for c in boot['cards'] if c['id'] not in cards]
        # Waydroid sizes Android's display from this window's early configures.
        r['boot_geometry'] = [g for g in boot['native_geometry'] if g['id'] not in cards]
        capture('waydroid-boot')
        await_value(tasks, lambda t: t != 'timeout' and any(row[2] == PACKAGE for row in t), seconds=180)
        r['app_task_seconds'] = round(time.monotonic() - started, 1)
        # Which Android image booted: the official one, or one of our own
        # builds (docs/WAYDROID_PATCHES.md).
        r['android_build'] = {name: waydroid('shell', '--', 'getprop', name, user=False, timeout=30).strip()
                              for name in ['ro.build.fingerprint', 'ro.build.display.id',
                                           'ro.vendor.build.fingerprint', 'ro.build.date.utc']}
        # Let windows settle; any extra window would appear here.
        time.sleep(10)
        current = request(socket, 'status')
        new = [c for c in current['cards'] if c['id'] not in cards]
        r['new_cards'] = new
        r['native_geometry'] = [g for g in current['native_geometry'] if g['id'] in [c['id'] for c in new]]
        r['android_bounds'] = bounds()
        if windowing:
            # Plan stages W0 and W2 (docs/WAYDROID_PATCHES.md): can Android's
            # app fill its card without a title bar? W0 asks at launch; 'key'
            # toggles with F11; 'maximized' uses our image's launch property.
            probe = dict(key=fullscreen_key_probe, maximized=launch_maximized_probe,
                         resize=lambda *a: launch_maximized_probe(*a, rotate=True),
                         keyboard=lambda *a: android_keyboard_probe(*a, directory=directory),
                         defaults=lambda *a: image_defaults_probe(*a, directory=directory),
                         host_keyboard=lambda *a: host_keyboard_probe(*a, directory=directory, tap=tap),
                         host_well=lambda *a: host_well_probe(*a, directory=directory, env=env),
                         keep_ready=keep_ready_probe,
                         wakelock=lambda *a: wakelock_probe(*a, apk=Path(directory).parent.parent / 'textfields.apk'),
                         wakelock_forward=lambda *a: wakelock_probe(
                             *a, apk=Path(directory).parent.parent / 'textfields.apk', env=env, forward=True),
                         installed=lambda *a: (lambda keyboard_, power_: dict(
                             keyboard=keyboard_, power=power_, passed=bool(keyboard_['passed'] and power_['passed'])))(
                             host_keyboard_probe(*a, directory=directory, tap=tap),
                             wakelock_probe(*a, apk=Path(directory).parent.parent / 'textfields.apk')),
                         host_all=lambda *a: (lambda cards_, well_: dict(
                             cards=cards_, well=well_, passed=bool(cards_['passed'] and well_['passed'])))(
                             host_keyboard_cards_probe(*a, directory=directory, tap=tap,
                                                       apk=Path(directory).parent.parent / 'textfields.apk'),
                             host_well_probe(*a, directory=directory, env=env)),
                         host_keyboard_cards=lambda *a: host_keyboard_cards_probe(
                             *a, directory=directory, tap=tap, apk=Path(directory).parent.parent / 'textfields.apk'),
                         ).get(windowing, windowing_probe)
            # The longer probes outlast Tarot's idle lock (120 s by default), and a
            # locked session hides its cards; hold the lock off until the
            # replay's last status read (putting 120 s back earlier, after more
            # than 120 s without input, locks at once).
            display = request(socket, 'status')['display_settings']
            r['idle_settings'] = dict(display['idle'], configurable=display['idle_configurable'])
            if display['idle_configurable']:
                request(socket, 'idle_timeouts', settings=dict(
                    display['idle'], lock_after_seconds=1800, off_after_seconds=1800))
                idle_restore = display['idle']
            r['windowing'] = probe(waydroid, socket, capture, cards)
            # The probes close and reopen the app; its card may be new.
            current = request(socket, 'status')
            new = [c for c in current['cards'] if c['id'] not in cards]
        if tap is not None and windowing not in ('host_keyboard', 'host_keyboard_cards', 'host_well', 'host_all', 'installed'):
            try:
                text_input(r, socket, tap, capture, directory, waydroid, screen)
            except Exception as error:
                r['text_input_error'] = '%s: %s' % (type(error).__name__, str(error)[:300])
        r['view'] = current['view']
        r['android_tasks_open'] = tasks()
        if audio is not None:
            r['audio'] = {}
            android_audio(r['audio'], socket, waydroid, audio, env, capture, screen, directory)
        if audio is not None:
            # While Android plays, Tarot holds a login1 sleep block (a real
            # sleep request is refused: "A non-root sleep block is active").
            # Stopping playback must release it so the phone can sleep again.
            assert r['audio']['playing']['inhibitor_held'], r['audio']['playing']
            subprocess.run(['waydroid', 'shell', '--', 'am', 'force-stop', MUSIC], capture_output=True, timeout=60)
            r['audio']['after_playback_stopped'] = await_value(
                lambda: audio_state(socket, env),
                lambda a: a['playback'] == 0 and not a['inhibitor_held'], seconds=30)
        if suspend is not None:
            # A real lock/suspend/wake/unlock with Android running and its app
            # shown; the cycle itself requires the same cards and view after.
            cycle = suspend()
            if audio is not None:
                r['audio']['after_suspend'] = audio_state(socket, env)
            r['suspend'] = dict(suspended_seconds=cycle.get('suspended_seconds'),
                                validated=cycle.get('validated'))
            r['waydroid_after_suspend'] = status()
            r['android_tasks_after_suspend'] = tasks()
            assert any(row[2] == PACKAGE for row in r['android_tasks_after_suspend']), r['android_tasks_after_suspend']
            capture('waydroid-after-suspend')
        capture('waydroid-card')
        assert len(new) == 1, new
        card = new[0]
        r['one_card'] = True
        if audio is not None:
            r['audio']['removed'] = stop_android_audio(waydroid)
            time.sleep(3)
            r['audio']['after_stop'] = audio_state(socket, env)
        request(socket, 'close', id=card['id'])
        state('waydroid-card-closed', lambda s: all(c['id'] != card['id'] for c in s['cards']), seconds=30)
        time.sleep(5)
        r['android_tasks_after_close'] = tasks()
        r['passed'] = True
        return r
    finally:
        if audio is not None and not r.get('audio', {}).get('removed'):
            try:
                r.setdefault('audio', {})['cleanup_removed'] = stop_android_audio(waydroid)
            except Exception as error:
                r.setdefault('audio', {})['cleanup_error'] = type(error).__name__
        try:
            waydroid('session', 'stop')
            r['waydroid_after'] = await_value(status, lambda s: s.get('Session') == 'STOPPED', seconds=60)
        except Exception as error:
            r['session_stop_error'] = type(error).__name__
            r['passed'] = False
        try:
            r['network_after'] = await_value(network, lambda n: n == r['network_before'], seconds=90)
        except AssertionError:
            r['network_after'] = network()
            r['passed'] = False
        after = request(socket, 'status')
        if 'cards' not in after:
            # A locked session reports only its lock state. A long run can reach
            # the idle lock while Waydroid and its network stop; the app's task
            # was already checked closed above.
            r['locked_at_end'] = 'lock' in after
            r['status_after_keys'] = sorted(after)[:20]
            if not r['locked_at_end']:
                r['passed'] = False
        r['cards_after'] = [c for c in after.get('cards', []) if c['id'] not in {c['id'] for c in before['cards']}]
        if idle_restore is not None:
            try:
                request(socket, 'idle_timeouts', settings=idle_restore)
                r['idle_restored'] = True
            except Exception as error:
                r['idle_restored'] = '%s: %s' % (type(error).__name__, str(error)[:200])
        (directory / 'waydroid-result.json').write_text(json.dumps(r, indent=2) + '\n')
