#!/bin/sh
# Only where AppArmor knows the rule in the profile; others need no permission.
if [ -e /etc/apparmor.d/abi/4.0 ]; then
  cp /opt/ploceus/apparmor /etc/apparmor.d/ploceus-browser
  if [ -d /sys/kernel/security/apparmor ] && command -v apparmor_parser >/dev/null; then
    apparmor_parser -r /etc/apparmor.d/ploceus-browser || true
  fi
fi
exit 0
