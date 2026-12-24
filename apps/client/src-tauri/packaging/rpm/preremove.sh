#!/bin/sh
set -eu

# Removes the device sync firewall rules the app added. Upgrades keep them.
if [ "${1:-}" = "0" ] && [ -x /usr/lib/ganbaru/ganbaru-sync-firewall ]; then
  /usr/lib/ganbaru/ganbaru-sync-firewall --manage-sync-firewall revoke-all || true
fi

exit 0
