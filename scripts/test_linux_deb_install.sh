#!/usr/bin/env bash
set -euo pipefail

if [[ "$#" -ne 1 ]]; then
  echo "usage: test_linux_deb_install.sh <package.deb>" >&2
  exit 2
fi

# The container images this script is run in (ubuntu:24.04, debian:13-slim) ship
# /etc/dpkg/dpkg.cfg.d/docker with `path-exclude=/usr/share/doc/*`, so dpkg installs the
# package WITHOUT its documentation and the licence check below fails for a package that
# carries it. That is a property of the image, not of the package -- and it is the reason the
# runner passed at 09:47 and the container failed at 09:49 on the same .deb.
#
# Reading the file list from dpkg-deb instead of the filesystem would hide a package that
# genuinely forgot the file, so the exclusion is turned OFF for this install rather than
# worked around: the check is what a person installing on a real host would get.
#
# The file that carries it is named `docker` in some images and `excludes` in others, so
# every drop-in is scanned rather than one guessed name: the first version looked only for
# `docker`, found nothing in ubuntu:24.04, and the failure repeated unchanged.
shopt -s nullglob
for dpkg_config in /etc/dpkg/dpkg.cfg.d/* /etc/dpkg/dpkg.cfg; do
  [[ -f "$dpkg_config" ]] || continue
  grep -q '^path-exclude=/usr/share/doc' "$dpkg_config" 2>/dev/null || continue
  echo "this image excludes /usr/share/doc from installation ($dpkg_config); restoring it" >&2
  # `apt_get` is declared below this block, so sudo is spelled out here rather than
  # reordering a file whose check order is the point.
  # BOTH directives matter. Ubuntu's drop-in carries
  #   path-exclude=/usr/share/doc/*
  #   path-include=/usr/share/doc/*/copyright
  # so commenting only the exclusion re-admits `copyright` and nothing else -- which is
  # exactly the pair this check saw: copyright present, SOURCE.txt absent, twice.
  # Two expressions on ONE sed, in BRE: the previous version used -E with an alternation
  # whose parentheses unbalanced the expression, and sed answered
  #   sed: -e expression #1, char 73: Unmatched ( or \(
  # which is how a fix becomes the next failure.
  for prefix in path-exclude path-include; do
    if [[ "$EUID" -eq 0 ]]; then
      sed -i "s|^${prefix}=/usr/share/doc|# ${prefix}=/usr/share/doc|" "$dpkg_config"
    else
      sudo sed -i "s|^${prefix}=/usr/share/doc|# ${prefix}=/usr/share/doc|" "$dpkg_config"
    fi
  done
  # Verified rather than assumed: the last two attempts recorded "restoring it" and then
  # reported the same missing file, so the log now carries what the file actually says.
  echo "this image's documentation rule now reads:" >&2
  grep -n 'path-exclude=/usr/share/doc\|path-include=/usr/share/doc' "$dpkg_config" >&2 || true
done
shopt -u nullglob

deb="$(realpath -- "$1")"
package_name="opencut-reinforced"
app="/opt/opencut-reinforced/or_app"
desktop="/usr/share/applications/io.github.huou07.or_app.desktop"
copyright_file="/usr/share/doc/opencut-reinforced/copyright"
temp_root="${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
launch_log="$(mktemp "$temp_root/or-deb-launch.XXXXXX")"
upgrade_dir="$(mktemp -d "$temp_root/or-deb-upgrade.XXXXXX")"
user_data_dir=""

# The copyright file must be the licence, not a pointer to one. `test -s` accepted
# anything from the day this test was written until the repository moved to
# GPL-3.0-or-later on 2026-12-02, and a one-line stub would have passed both before
# and after the move.
#
# It used to be a chain of `|| return 1` under `set -e`, so a failure exited 1 and printed
# NOTHING: the CI job showed an install log with no line saying which of five facts was
# missing. It names the first missing one now, because a check that cannot say what it wanted
# is indistinguishable from no check when it is the only signal.
test_gpl_notice() {
  local source_file="/usr/share/doc/$package_name/SOURCE.txt"
  if [[ ! -s "$copyright_file" ]]; then
    echo "the installed package has no copyright file at $copyright_file" >&2
    return 1
  fi
  if ! grep -Fq 'GNU GENERAL PUBLIC LICENSE' "$copyright_file"; then
    echo "$copyright_file does not carry the GNU GPL text" >&2
    return 1
  fi
  if ! grep -Fq 'Version 3, 29 June 2007' "$copyright_file"; then
    echo "$copyright_file does not name GPL version 3" >&2
    return 1
  fi
  # GPLv3 section 6: a binary distribution carries the offer of corresponding source.
  if [[ ! -s "$source_file" ]]; then
    echo "the installed package offers no source at $source_file" >&2
    # WHAT the image installed, not what it should have: ubuntu:24.04 needed two dpkg
    # directives commented before this file appeared, and debian:13-slim fails with no
    # exclusion at all -- so the next question is which of the two the directory holds.
    echo "the package's documentation directory holds:" >&2
    ls -la "$(dirname -- "$source_file")" >&2 2>&1 || true
    echo "the package's own file list says:" >&2
    dpkg-query -L "$package_name" 2>/dev/null | grep -F 'usr/share/doc' >&2 || true
    return 1
  fi
  if ! grep -Fq 'GNU General Public License' "$source_file"; then
    echo "$source_file does not name the GNU General Public License" >&2
    return 1
  fi
}

cleanup() {
  if [[ -n "$user_data_dir" ]]; then
    rm -rf -- "$user_data_dir"
  fi
  rm -rf -- "$upgrade_dir"
  rm -f -- "$launch_log"
}
trap cleanup EXIT

apt_get() {
  if [[ "$EUID" -eq 0 ]]; then
    "$@"
  else
    sudo "$@"
  fi
}

test -s "$deb"
mkdir -p "$HOME/Documents"
user_data_dir="$(mktemp -d "$HOME/Documents/or-deb-package-check.XXXXXX")"
sentinel="$user_data_dir/user-data.txt"
printf 'user data survives package upgrades and removal\n' > "$sentinel"

# Build a lower-version copy of the same package payload so apt performs a real
# package upgrade. This proves dpkg replaces an installed version while files a
# user saved beside the app remain intact.
old_root="$upgrade_dir/old-package"
old_deb="$upgrade_dir/opencut-reinforced-previous.deb"
mkdir -p "$old_root"
dpkg-deb --extract "$deb" "$old_root"
dpkg-deb --control "$deb" "$old_root/DEBIAN"
old_version="0.0.0~preview.0.1+upgrade-test"
current_version="$(dpkg-deb -f "$deb" Version)"
if dpkg --compare-versions "$current_version" le "$old_version"; then
  echo "package version $current_version must be newer than upgrade fixture $old_version" >&2
  exit 1
fi
sed -i "s/^Version:.*/Version: $old_version/" "$old_root/DEBIAN/control"
dpkg-deb --build --root-owner-group "$old_root" "$old_deb"

apt_get apt-get install --yes --no-install-recommends "$old_deb"
test "$(dpkg-query -W -f='${Status}' "$package_name")" = "install ok installed"
test "$(dpkg-query -W -f='${Version}' "$package_name")" = "$old_version"
test -x "$app"
test -s "$desktop"
test_gpl_notice
grep -Fxq "Exec=$app" "$desktop"
dpkg -L "$package_name" | grep -Fx "$desktop"
dpkg -L "$package_name" | grep -Fx "$app"
dpkg -L "$package_name" | grep -Fx "$copyright_file"

apt_get apt-get install --yes --no-install-recommends "$deb"
test "$(dpkg-query -W -f='${Status}' "$package_name")" = "install ok installed"
test "$(dpkg-query -W -f='${Version}' "$package_name")" = "$current_version"
test -x "$app"
test -s "$desktop"
test_gpl_notice
test -s "$sentinel"
grep -Fxq "Exec=$app" "$desktop"
dpkg -L "$package_name" | grep -Fx "$desktop"
dpkg -L "$package_name" | grep -Fx "$app"
dpkg -L "$package_name" | grep -Fx "$copyright_file"

if ! command -v xvfb-run >/dev/null || ! command -v xauth >/dev/null; then
  apt_get apt-get update
  apt_get apt-get install --yes --no-install-recommends xvfb xauth
fi

set +e
xvfb-run -a timeout --signal=TERM 20s "$app" > "$launch_log" 2>&1
launch_status=$?
set -e
if [[ "$launch_status" -ne 124 ]]; then
  cat "$launch_log" >&2
  echo "installed editor exited before the launch smoke-test timeout (status $launch_status)" >&2
  exit 1
fi

apt_get apt-get purge --yes "$package_name"
test ! -e "$app"
test ! -e "$desktop"
test ! -e "$copyright_file"
if dpkg-query -W -f='${Status}' "$package_name" >/dev/null 2>&1; then
  echo "package $package_name remains registered after purge" >&2
  exit 1
fi
test -s "$sentinel"
echo "Debian package install, upgrade, launcher, runtime start, purge, and project-data preservation passed."
