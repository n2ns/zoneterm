# Supply the verified release to the installer to bypass its registry download.
if [[ $arch == x64 ]] && ! grep -qwi avx2 /proc/cpuinfo; then arch+=-baseline; fi
if [[ -e /etc/alpine-release ]] || ldd --version 2>&1 | grep -qi musl; then arch+=-musl; fi
download_release anomalyco/opencode
test -x opencode
install_script https://opencode.ai/v2/install bash --no-modify-path --binary "$work/opencode"
