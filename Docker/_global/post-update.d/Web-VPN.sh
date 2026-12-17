# Web-VPN customizations (Docker/CUSTOMIZATIONS.md "Web-VPN"). Prints no exit IP.
if want gluetun searxng web-fetch yacy; then
  check web-vpn.tunnel-exit '^ok tunnel searxng$' "$(curl -s -m 10 "http://$(sed -n 's/^STATUS_PORT=//p' "$(dirname "${BASH_SOURCE[0]}")/../../Web-VPN/.env")/status" | python3 -c 'import json,sys; s=json.load(sys.stdin); print(s.get("exit_check"), "tunnel" if s.get("tunnel") else "no-tunnel", "searxng" if s.get("searxng") else "no-searxng")' 2>&1)"
  check web-vpn.watch-timers '^active active$' "$(systemctl is-active web-vpn-exit-watch.timer web-vpn-netns-watch.timer | xargs)"
  check web-vpn.netns-shared '^same$' "$(g=$(docker inspect -f '{{.Id}}' web-vpn-gluetun); for c in web-vpn-searxng web-vpn-fetch web-vpn-yacy; do [[ $(docker inspect -f '{{.HostConfig.NetworkMode}}' $c) == "container:$g" ]] || echo "$c not in gluetun's netns"; done | head -1 | grep . || echo same)"
  for c in web-vpn-gluetun web-vpn-searxng web-vpn-yacy; do check "web-vpn.image-pin ${c#web-vpn-}" '^same ' "$(pinned_image $c)"; done
fi
