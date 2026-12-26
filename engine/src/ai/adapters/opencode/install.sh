# Supply the verified release to the installer to bypass its registry download.
has_avx2() {
    if [[ $os == darwin ]]; then
        [[ $(sysctl -n hw.optional.avx2_0 2>/dev/null) == 1 ]]
    else
        grep -qwi avx2 /proc/cpuinfo
    fi
}
if [[ $arch == x64 ]] && ! has_avx2; then arch+=-baseline; fi
if [[ -e /etc/alpine-release ]] || ldd --version 2>&1 | grep -qi musl; then arch+=-musl; fi
if [[ $os == darwin ]]; then format=zip; else format=tar.gz; fi
download_release anomalyco/opencode "$format"
test -x opencode
install_script https://opencode.ai/v2/install bash --no-modify-path --binary "$work/opencode"
