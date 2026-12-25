"""A ModemManager stand-in on a private bus, for testing Tarot's phone apps without a
SIM. It also offers CallAudio, and org.tarot.Test to ring and to deliver texts.

    with ModemFixture() as modem:
        environment = modem.environment   # DBUS_SESSION_BUS_ADDRESS and TAROT_MODEM_BUS
        modem.ring('+15550109999')
"""
import datetime
import os
import subprocess
import threading

import gi
gi.require_version('Gio', '2.0')
from gi.repository import Gio, GLib

ROOT = '/org/freedesktop/ModemManager1'
MODEM = ROOT+'/Modem/0'
XML = '''<node>
<interface name="org.freedesktop.DBus.ObjectManager">
 <method name="GetManagedObjects"><arg type="a{oa{sa{sv}}}" direction="out"/></method>
</interface>
<interface name="org.freedesktop.ModemManager1.Modem">
 <property name="State" type="i" access="read"/><property name="StateFailedReason" type="u" access="read"/>
 <property name="UnlockRequired" type="u" access="read"/><property name="SignalQuality" type="(ub)" access="read"/>
 <property name="OwnNumbers" type="as" access="read"/>
 <property name="Sim" type="o" access="read"/><property name="UnlockRetries" type="a{uu}" access="read"/>
</interface>
<interface name="org.freedesktop.ModemManager1.Sim">
 <method name="SendPin"><arg type="s" direction="in"/></method>
 <method name="SendPuk"><arg type="s" direction="in"/><arg type="s" direction="in"/></method>
</interface>
<interface name="org.freedesktop.ModemManager1.Modem.Modem3gpp"><property name="OperatorName" type="s" access="read"/></interface>
<interface name="org.freedesktop.ModemManager1.Modem.Voice">
 <method name="ListCalls"><arg type="ao" direction="out"/></method>
 <method name="CreateCall"><arg type="a{sv}" direction="in"/><arg type="o" direction="out"/></method>
 <method name="DeleteCall"><arg type="o" direction="in"/></method>
 <signal name="CallAdded"><arg type="o"/></signal><signal name="CallDeleted"><arg type="o"/></signal>
</interface>
<interface name="org.freedesktop.ModemManager1.Modem.Messaging">
 <method name="List"><arg type="ao" direction="out"/></method>
 <method name="Create"><arg type="a{sv}" direction="in"/><arg type="o" direction="out"/></method>
 <method name="Delete"><arg type="o" direction="in"/></method>
 <signal name="Added"><arg type="o"/><arg type="b"/></signal><signal name="Deleted"><arg type="o"/></signal>
</interface>
<interface name="org.freedesktop.ModemManager1.Call">
 <method name="Start"/><method name="Accept"/><method name="Hangup"/>
 <method name="SendDtmf"><arg type="s" direction="in"/></method>
 <property name="State" type="i" access="read"/><property name="Direction" type="i" access="read"/>
 <property name="Number" type="s" access="read"/>
 <signal name="StateChanged"><arg type="i"/><arg type="i"/><arg type="u"/></signal>
</interface>
<interface name="org.freedesktop.ModemManager1.Sms">
 <method name="Send"/>
 <property name="State" type="u" access="read"/><property name="PduType" type="u" access="read"/>
 <property name="Number" type="s" access="read"/><property name="Text" type="s" access="read"/>
 <property name="Timestamp" type="s" access="read"/>
</interface>
<interface name="org.mobian_project.CallAudio">
 <method name="EnableSpeaker"><arg type="b" direction="in"/><arg type="b" direction="out"/></method>
 <method name="MuteMic"><arg type="b" direction="in"/><arg type="b" direction="out"/></method>
 <property name="SpeakerState" type="u" access="read"/><property name="MicState" type="u" access="read"/>
</interface>
<interface name="org.tarot.Test">
 <method name="Ring"><arg type="s" direction="in"/></method>
 <method name="Receive"><arg type="s" direction="in"/><arg type="s" direction="in"/></method>
</interface>
</node>'''


class ModemFixture:
    def __init__(self, sim=True, pin=None):
        """`pin` locks the SIM until it is sent."""
        self.sim, self.pin = sim, pin
        self.tries = 3
        # What a test can break.
        self.keeps_texts, self.refuses_texts = False, False
        self.asked = 0
        self.calls, self.sms = {}, {}
        self.counter = 0
        self.sent, self.tones, self.log = [], [], []
        self.speaker, self.muted = False, False
        self.lock = threading.Lock()

    def __enter__(self):
        self.daemon = subprocess.Popen(['dbus-daemon', '--session', '--print-address', '--nofork'],
                                       stdout=subprocess.PIPE, text=True)
        self.address = self.daemon.stdout.readline().strip()
        self.environment = dict(DBUS_SESSION_BUS_ADDRESS=self.address, TAROT_MODEM_BUS='session')
        self.context = GLib.MainContext.new()
        ready = threading.Event()
        self.thread = threading.Thread(target=self.serve, args=(ready,), daemon=True)
        self.thread.start()
        assert ready.wait(10)
        return self

    def __exit__(self, *_):
        self.loop.quit()
        self.daemon.terminate()
        self.daemon.wait()

    # The bus thread.
    def serve(self, ready):
        self.context.push_thread_default()
        self.bus = Gio.DBusConnection.new_for_address_sync(
            self.address, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION)
        self.node = Gio.DBusNodeInfo.new_for_xml(XML)
        names = ['org.freedesktop.DBus.ObjectManager', 'org.freedesktop.ModemManager1.Modem',
                 'org.freedesktop.ModemManager1.Modem.Modem3gpp', 'org.freedesktop.ModemManager1.Modem.Voice',
                 'org.freedesktop.ModemManager1.Modem.Messaging']
        self.register(ROOT, names[:1])
        self.register(MODEM, names[1:])
        self.register(ROOT+'/SIM/0', ['org.freedesktop.ModemManager1.Sim'])
        self.register('/org/mobian_project/CallAudio', ['org.mobian_project.CallAudio'])
        self.register('/org/tarot/Test', ['org.tarot.Test'])
        for name in ('org.freedesktop.ModemManager1', 'org.mobian_project.CallAudio', 'org.tarot.Test'):
            self.bus.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'RequestNameOwnership'
                               if False else 'RequestName', GLib.Variant('(su)', (name, 4)), None, 0, -1, None)
        self.loop = GLib.MainLoop.new(self.context, False)
        ready.set()
        self.loop.run()

    def register(self, path, interfaces):
        for name in interfaces:
            self.bus.register_object(path, self.node.lookup_interface(name), self.method, self.property, None)

    def interface_properties(self, path, name):
        if name == 'org.freedesktop.ModemManager1.Modem':
            state = -1 if not self.sim else 2 if self.pin else 11
            lock = 1 if not self.pin else 2 if self.tries else 4
            return {'Sim': GLib.Variant('o', ROOT+'/SIM/0'), 'UnlockRetries': GLib.Variant('a{uu}', {2: self.tries, 4: 10}),
                    'State': GLib.Variant('i', state), 'StateFailedReason': GLib.Variant('u', 0 if self.sim else 2),
                    'UnlockRequired': GLib.Variant('u', lock), 'SignalQuality': GLib.Variant('(ub)', (72, True)),
                    'OwnNumbers': GLib.Variant('as', ['+15550100000'])}
        if name == 'org.freedesktop.ModemManager1.Modem.Modem3gpp':
            return {'OperatorName': GLib.Variant('s', 'Test network')}
        if name == 'org.freedesktop.ModemManager1.Call':
            call = self.calls[path]
            return {'State': GLib.Variant('i', call['state']), 'Direction': GLib.Variant('i', call['direction']),
                    'Number': GLib.Variant('s', call['number'])}
        if name == 'org.freedesktop.ModemManager1.Sms':
            sms = self.sms[path]
            return {key: GLib.Variant(kind, sms[key]) for key, kind in
                    (('State', 'u'), ('PduType', 'u'), ('Number', 's'), ('Text', 's'), ('Timestamp', 's'))}
        if name == 'org.mobian_project.CallAudio':
            return {'SpeakerState': GLib.Variant('u', int(self.speaker)), 'MicState': GLib.Variant('u', int(self.muted))}
        return {}

    def property(self, _bus, _sender, path, interface, name):
        return self.interface_properties(path, interface)[name]

    def objects(self):
        result = {MODEM: {name: self.interface_properties(MODEM, name) for name in (
            'org.freedesktop.ModemManager1.Modem', 'org.freedesktop.ModemManager1.Modem.Modem3gpp',
            'org.freedesktop.ModemManager1.Modem.Voice', 'org.freedesktop.ModemManager1.Modem.Messaging')}}
        return GLib.Variant('(a{oa{sa{sv}}})', (result,))

    def add_call(self, number, direction, state):
        self.counter += 1
        path = f'{ROOT}/Call/{self.counter}'
        self.calls[path] = dict(number=number, direction=direction, state=state)
        self.bus.register_object(path, self.node.lookup_interface('org.freedesktop.ModemManager1.Call'),
                                 self.method, self.property, None)
        self.bus.emit_signal(None, MODEM, 'org.freedesktop.ModemManager1.Modem.Voice', 'CallAdded',
                             GLib.Variant('(o)', (path,)))
        return path

    def set_state(self, path, state):
        old = self.calls[path]['state']
        self.calls[path]['state'] = state
        self.log.append((path, state))
        self.bus.emit_signal(None, path, 'org.freedesktop.ModemManager1.Call', 'StateChanged',
                             GLib.Variant('(iiu)', (old, state, 0)))

    def last_state(self):
        """What a call changed to last, or None before the first change."""
        return self.log[-1][1] if self.log else None

    def add_sms(self, number, text, received):
        self.counter += 1
        path = f'{ROOT}/SMS/{self.counter}'
        stamp = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec='seconds')
        self.sms[path] = dict(State=3 if received else 1, PduType=1 if received else 2, Number=number, Text=text,
                              Timestamp=stamp if received else '')
        self.bus.register_object(path, self.node.lookup_interface('org.freedesktop.ModemManager1.Sms'),
                                 self.method, self.property, None)
        self.bus.emit_signal(None, MODEM, 'org.freedesktop.ModemManager1.Modem.Messaging', 'Added',
                             GLib.Variant('(ob)', (path, received)))
        return path

    def method(self, _bus, _sender, path, interface, method, parameters, invocation):
        values = parameters.unpack()
        reply = None
        with self.lock:
            self.asked += 1
            if method == 'GetManagedObjects':
                invocation.return_value(self.objects())
                return
            if method == 'ListCalls':
                reply = GLib.Variant('(ao)', (list(self.calls),))
            elif method == 'CreateCall':
                path_ = self.add_call(values[0]['number'], 2, 0)
                reply = GLib.Variant('(o)', (path_,))
            elif method == 'DeleteCall':
                self.calls.pop(values[0], None)
            elif method == 'Start':
                self.set_state(path, 1)
                # The far end rings, unless it has already answered.
                self.later(300, lambda: self.calls.get(path, {}).get('state') == 1 and self.set_state(path, 2))
            elif method == 'Accept':
                self.set_state(path, 4)
            elif method == 'Hangup':
                self.set_state(path, 7)
            elif method == 'SendDtmf':
                self.tones.append(values[0])
            elif method == 'List':
                reply = GLib.Variant('(ao)', (list(self.sms),))
            elif method == 'Create':
                reply = GLib.Variant('(o)', (self.add_sms(values[0]['number'], values[0]['text'], False),))
            elif method in ('SendPin', 'SendPuk'):
                right = values[0] == self.pin if method == 'SendPin' else values[0] == '12345678'
                self.tries = 3 if right else max(self.tries-1, 0)
                self.pin = None if right else self.pin
                self.modem_changed()
                if not right:
                    invocation.return_dbus_error('org.freedesktop.ModemManager1.Error.MobileEquipment.IncorrectPassword', 'Wrong')
                    return
            elif method == 'Delete' and self.keeps_texts:
                invocation.return_dbus_error('org.freedesktop.ModemManager1.Error.Core.Failed', 'The SIM is busy')
                return
            elif method == 'Send' and self.refuses_texts:
                invocation.return_dbus_error('org.freedesktop.ModemManager1.Error.Core.Failed', 'Not subscribed')
                return
            elif method == 'Delete':
                self.sms.pop(values[0], None)
            elif method == 'Send':
                self.sms[path]['State'] = 5
                self.sent.append((self.sms[path]['Number'], self.sms[path]['Text']))
            elif method == 'EnableSpeaker':
                self.speaker = values[0]
                reply = GLib.Variant('(b)', (True,))
            elif method == 'MuteMic':
                self.muted = values[0]
                reply = GLib.Variant('(b)', (True,))
            elif method == 'Ring':
                self.add_call(values[0], 1, 3)
            elif method == 'Receive':
                self.add_sms(values[0], values[1], True)
        invocation.return_value(reply)

    def modem_changed(self):
        name = 'org.freedesktop.ModemManager1.Modem'
        values = self.interface_properties(MODEM, name)
        changed = {key: values[key] for key in ('State', 'UnlockRequired', 'UnlockRetries')}
        self.bus.emit_signal(None, MODEM, 'org.freedesktop.DBus.Properties', 'PropertiesChanged',
                             GLib.Variant('(sa{sv}as)', (name, changed, [])))

    def named(self, present):
        """The service leaves the bus, with its calls, or comes back."""
        def change():
            if not present:
                self.calls.clear()
            self.bus.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus',
                               'RequestName' if present else 'ReleaseName',
                               GLib.Variant('(su)', ('org.freedesktop.ModemManager1', 4)) if present
                               else GLib.Variant('(s)', ('org.freedesktop.ModemManager1',)), None, 0, -1, None)
        self.later(0, change)

    def later(self, milliseconds, action):
        """Run on the bus thread's own loop."""
        source = GLib.timeout_source_new(milliseconds)
        source.set_callback(lambda *_: action() and False)
        source.attach(self.context)

    def answered_by_other_side(self):
        """The outgoing call is picked up."""
        with self.lock:
            for path, call in self.calls.items():
                if call['direction'] == 2 and call['state'] in (1, 2):
                    self.later(0, lambda path=path: self.set_state(path, 4))

    def test(self, method, *arguments):
        subprocess.run(['dbus-send', '--session', '--type=method_call', '--print-reply', '--dest=org.tarot.Test',
                        '/org/tarot/Test', f'org.tarot.Test.{method}', *[f'string:{value}' for value in arguments]],
                       env=dict(os.environ, **self.environment), check=True, capture_output=True)

    def ring(self, number):
        self.test('Ring', number)

    def receive(self, number, text):
        self.test('Receive', number, text)
