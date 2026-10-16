import type { ComponentType } from "svelte";
import { Printer, Bluetooth, Volume2, Network, Terminal, Mail, HardDrive, Monitor, Shield, Clock, Package, Zap, Settings } from "lucide-svelte";

// A small icon that says what kind of service it is, read from its name. The
// first match wins; anything else gets the plain cog.
const ICONS: [RegExp, ComponentType][] = [
  [/cups|printer|sane/i, Printer],
  [/bluetooth|bluez/i, Bluetooth],
  [/pipewire|pulse|alsa|sound|audio|wireplumber/i, Volume2],
  [/sshd?[.@-]|^ssh/i, Terminal],
  [/network|wpa_|wifi|wlan|dhcp|avahi|resolved|modem|vpn|wireguard|firewall|ufw/i, Network],
  [/mail|exim|postfix/i, Mail],
  [/udisks|disk|smart|lvm|mdadm|mdmonitor|fstrim|nfs|rpcbind|storage/i, HardDrive],
  [/lightdm|gdm|sddm|display|x11|xorg|plymouth/i, Monitor],
  [/apparmor|polkit|audit|fail2ban/i, Shield],
  [/cron|anacron|^atd|timer/i, Clock],
  [/apt|dpkg|packagekit|snap|flatpak|fwupd|update/i, Package],
  [/thermald|tlp|power|upower|battery|laptop/i, Zap],
];

export function iconFor(name: string): ComponentType {
  return ICONS.find(([pattern]) => pattern.test(name))?.[1] ?? Settings;
}
