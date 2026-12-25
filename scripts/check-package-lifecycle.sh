#!/bin/sh
# Install, upgrade, interrupt and remove Tarot's packages in a container, and check after
# each step that the phone could still show its login screen and that nobody's settings
# were touched. Usage:
#   scripts/check-package-lifecycle.sh OLD_FOLDER NEW_FOLDER [SESSION_BUS_APK]
# The folders hold the output of two builds of scripts/build-package.sh. On another
# processor the container runs through qemu-user. It fetches Alpine's packages. Without
# the session bus's package an empty one stands in for it.
set -eu
[ $# = 2 ] || [ $# = 3 ] || { sed -n '2,9s/^# \{0,1\}//p' "$0" >&2; exit 2; }
tarot_old=$(realpath "$1") tarot_new=$(realpath "$2") tarot_bus=$(realpath "${3:-/dev/null}")
exec podman run --rm --platform linux/arm64 --security-opt label=disable \
    -v "$tarot_old:/old:ro" -v "$tarot_new:/new:ro" -v "$tarot_bus:/bus.apk:ro" \
    "${TAROT_ALPINE_IMAGE:-docker.io/arm64v8/alpine:3.24}" sh -euc '
say() { echo "PASS: $*"; }
fail() { echo "FAIL: $*" >&2; exit 1; }
packages() { ls "$1"/tarot-0*.apk "$1"/tarot-apps-0*.apk; }
put() { apk add --quiet --no-cache --allow-untrusted $(packages "$1"); }
payload() { for part in $(packages "$1"); do tar -tzf "$part" 2>/dev/null; done | grep "^usr/.*[^/]$" | sort -u; }
sums() { for part in $(packages "$1"); do
    rm -rf /tmp/unpacked; mkdir /tmp/unpacked; tar -xzf "$part" -C /tmp/unpacked 2>/dev/null
    (cd /tmp/unpacked; find usr -type f -exec sha256sum {} +); done | sort -k2; }
runs() { tarot-keyboard 2>&1 | grep -q input-method || fail "tarot-keyboard does not start"
    for program in tarot tarot-session tarot-lock; do
    "$program" --help >/dev/null || fail "$program does not start"; done; }
# What greetd reads: the session of its login screen, and a PAM service that is there.
greeter() {
    file=$(sed -n "s/^cfgfile=\"\(.*\)\"$/\1/p" /etc/conf.d/greetd)
    grep -q "phrog-greetd-session" "$file" || fail "no login screen in $file"
    service=$(sed -n "s/^service = \"\(.*\)\"$/\1/p" "$file")
    [ -f "/etc/pam.d/${service:-greetd}" ] || fail "greetd has no PAM service"
}

apk add --quiet --no-cache greetd
mkdir -p /etc/greetd /etc/conf.d
adduser -D person
cat > /etc/greetd/phrog.toml <<EOF
[terminal]
vt = 7

[default_session]
command = "/usr/libexec/phrog-greetd-session"
user = "greetd"
EOF
printf "%s\n" "# Configuration for greetd" "cfgfile=\"/etc/greetd/phrog.toml\"" > /etc/conf.d/greetd
[ -f /etc/pam.d/greetd ] || cp /etc/pam.d/other /etc/pam.d/greetd
cp /etc/conf.d/greetd /tmp/conf.before
mkdir -p /home/person/.config/tarot; echo "version = 7" > /home/person/.config/tarot/settings.toml
settings=$(sha256sum /home/person/.config/tarot/settings.toml)

if [ -s /bus.apk ]; then apk add --quiet --no-cache --allow-untrusted /bus.apk
else apk add --quiet --no-cache --virtual tarot-session-bus dbus; fi
put /old; runs; greeter
cmp -s /etc/conf.d/greetd /tmp/conf.before || fail "installing changed the login screen"
say "installed; the login screen is as before"

PKEXEC_UID=$(id -u person) /usr/libexec/tarot-boot-destination set tarot >/dev/null
/usr/libexec/tarot-sleep-policy set on >/dev/null
greeter
(cd /etc; find tarot pam.d elogind conf.d -type f -exec sha256sum {} + | sort -k2) > /tmp/etc.before
put /new; runs; greeter
(cd /etc; find tarot pam.d elogind conf.d -type f -exec sha256sum {} + | sort -k2) > /tmp/etc.after
diff /tmp/etc.before /tmp/etc.after || fail "the upgrade changed the configuration"
say "upgraded; direct start, sleep setting and PAM are as before"

# Cut off at any moment, each program must be the old one or the new one, whole.
sums /old > /tmp/sums.old; sums /new > /tmp/sums.new
cat /tmp/sums.old /tmp/sums.new | sort -u > /tmp/sums.either
from=new to=old cut=0
for delay in 0.3 0.6 0.9 1.2 1.5 1.8 2.1 2.4 2.7 3.0 3.5 4 5 6; do
    ( put "/$to" ) >/dev/null 2>&1 & child=$!
    sleep $delay
    # Only this container has an apk to kill.
    if pkill -KILL -x apk 2>/dev/null || pkill -KILL -f "apk add" 2>/dev/null; then cut=$((cut+1)); fi
    wait $child 2>/dev/null || true
    (cd /; sort -u /tmp/sums.old /tmp/sums.new | cut -c67- | sort -u | while read -r file; do
        [ ! -f "$file" ] || sha256sum "$file"; done) > /tmp/sums.now
    broken=$(sort -u /tmp/sums.now | grep -vxF -f /tmp/sums.either || true)
    [ -z "$broken" ] || fail "after $delay s: $broken"
    runs; greeter
    put "/$to"; runs
    swap=$from; from=$to; to=$swap
done
[ $cut -gt 3 ] || fail "only $cut installations were cut off"
[ -z "$(find / -xdev -name ".apk.*" 2>/dev/null)" ] || fail "leftovers of an interrupted upgrade"
say "$cut upgrades cut off: every program stayed whole, and the next upgrade repaired the rest"

put /new
apk del --quiet tarot-apps tarot
cmp /etc/conf.d/greetd /tmp/conf.before || fail "removing did not restore the login screen"
left=$(find /etc /usr -xdev -name "*tarot*" ! -path "*/tarot-dbus-daemon" ! -path "*tarot-session-bus*")
[ -z "$left" ] || fail "left behind: $left"
greeter
say "removed; the login screen is as it was before Tarot, and nothing is left"

put /new
PKEXEC_UID=$(id -u person) /usr/libexec/tarot-boot-destination set tarot >/dev/null
rm /etc/tarot/boot-destination
apk del --quiet tarot-apps tarot 2>/dev/null || true
! apk info -e tarot >/dev/null || fail "a failing script kept the package"
greeter
say "removed with a damaged record: greetd still has its login screen"

[ "$settings" = "$(sha256sum /home/person/.config/tarot/settings.toml)" ] || fail "settings changed"
say "nobody'"'"'s settings were touched"
'
