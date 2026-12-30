#!/usr/bin/env bash
# Watch what the app sends from a rooted emulator (docs/network-requests.md).
#
#   android-traffic.sh watch   count the installed app's packets from now on
#   android-traffic.sh quiet   fail if it sent anything off the device
#   android-traffic.sh seen    fail unless it did (proves the watching works)
#   android-traffic.sh save <pcap>
#                              fetch the name lookups of the whole device
#   android-traffic.sh names <pcap> <host>...
#                              fail on a lookup of a host that is not listed,
#                              or when a listed "+host" was not looked up
#
# Packets are counted by the app's user id, so other apps do not matter and
# an address without a name is seen too. Android looks names up on the app's
# behalf, so lookups are captured for the whole device, on the device: the
# emulator's own capture misses its Wi-Fi.
set -euo pipefail

app=app.privatebrowser
chain=pb_traffic
lookups=/data/local/tmp/lookups.pcap

uid() {
  adb shell pm list packages -U "$app" | tr -d '\r' \
    | sed -nE "s/^package:$app uid:([0-9]+).*/\1/p" | head -n 1
}

# Packets counted by the two rules of the chain: on the device, off it.
packets() {
  adb shell "iptables -w -nvx -L $chain; ip6tables -w -nvx -L $chain" | tr -d '\r' \
    | awk -v want="$1" '$3 == "RETURN" { n[++i % 2 ? "local" : "away"] += $1 }
                        END { print n[want] + 0 }'
}

case "${1:-}" in
  watch)
    id=$(uid || true)
    [[ -n "$id" ]] || { echo "traffic: $app is not installed" >&2; exit 1; }
    # Encrypted lookups would hide the names.
    adb shell settings put global private_dns_mode off
    for tool in "iptables 127.0.0.0/8" "ip6tables ::1/128"; do
      read -r cmd here <<<"$tool"
      adb shell "set -e; $cmd -w -N $chain 2>/dev/null || $cmd -w -F $chain
        $cmd -w -A $chain -d $here -j RETURN
        $cmd -w -A $chain -j RETURN
        $cmd -w -I OUTPUT -m owner --uid-owner $id -j $chain"
    done
    if ! adb shell pidof tcpdump > /dev/null; then
      adb shell "nohup tcpdump -i any -U -w $lookups port 53 > /dev/null 2>&1 &"
      sleep 2
      adb shell pidof tcpdump > /dev/null \
        || { echo "traffic: cannot capture lookups" >&2; exit 1; }
    fi
    echo "traffic: watching $app"
    ;;
  quiet)
    # The test site is on the device: without it the wrong app was watched.
    if (( $(packets local) == 0 )); then
      echo "traffic: FAIL. Saw none of the app's traffic, not even to the test site." >&2
      exit 1
    fi
    if (( $(packets away) > 0 )); then
      echo "traffic: FAIL. The app sent $(packets away) packets nobody asked for." >&2
      echo "See docs/network-requests.md; the capture names the hosts." >&2
      exit 1
    fi
    echo "traffic: OK, nothing left the device"
    ;;
  seen)
    if (( $(packets away) == 0 )); then
      echo "traffic: FAIL. A page was opened, but no traffic was seen." >&2
      exit 1
    fi
    echo "traffic: OK, the page's own traffic was seen"
    ;;
  save)
    adb shell pkill tcpdump || true
    sleep 1
    adb pull "$lookups" "$2" > /dev/null
    ;;
  names)
    pcap="$2"
    shift 2
    names=$(tshark -r "$pcap" -Y 'dns.flags.response == 0' \
      -T fields -e dns.qry.name | tr ',' '\n' | sort -u)
    echo "$names"
    bad=0
    for host in "$@"; do
      if [[ "$host" == +* ]] && ! grep -qxF "${host#+}" <<<"$names"; then
        echo "traffic: FAIL. No lookup of ${host#+}: the capture misses things." >&2
        bad=1
      fi
    done
    extra=$(grep -vxF -f <(printf '%s\n' "${@#+}") <<<"$names" || true)
    if [[ -n "$extra" ]]; then
      echo "traffic: FAIL. Nobody asked for: $extra" >&2
      bad=1
    fi
    exit "$bad"
    ;;
  *)
    sed -n '2,20p' "$0" >&2
    exit 2
    ;;
esac
