#!/bin/sh
# An upgrade runs this too, for the old version: the profile stays while the app does.
if [ ! -e /opt/ploceus/ploceus-browser ] && [ -e /etc/apparmor.d/ploceus-browser ]; then
  if [ -d /sys/kernel/security/apparmor ] && command -v apparmor_parser >/dev/null; then
    apparmor_parser -R /etc/apparmor.d/ploceus-browser || true
  fi
  rm -f /etc/apparmor.d/ploceus-browser
fi
exit 0
