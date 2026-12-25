# matched comparisons: every step rebuilds all workspace crates, dependencies stay built
rebuild() { git ls-files -z -- '*.rs' | xargs -0 touch -c; }
t() { local n=$1 s=$(date +%s) r=0; shift; "$@" > "$n.log" 2>&1 || r=$?; echo "LAB $V $n $(( $(date +%s) - s ))s rc=$r compiled=$(grep -c Compiling "$n.log")"; [ $r = 0 ] || grep -vE '^test .* ok$' "$n.log" | tail -40
  h=$(ls target/cargo-timings/cargo-timing-*.html 2>/dev/null | head -1); [ -n "$h" ] && mv "$h" "$n.html"; rm -rf target/cargo-timings; return 0; }
sum() { grep '^test result' "$1.log" | awk -v v="$V $1" '{p+=$4;f+=$6;i+=$8} END{print "LAB", v, "passed", p, "failed", f, "ignored", i, "groups", NR}'
  awk '/Running|Doc-tests/{n=$0} /^test result/{split($0,a,"finished in ");if(a[2]+0>3) print a[2]+0, n}' "$1.log" | sort -rn | head -12; }
