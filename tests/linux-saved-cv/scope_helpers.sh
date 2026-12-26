# Shared, nonprivileged validation of the fixed runtime alias and PID vector.
# No fixture is created and no namespaces, mounts or accounts are changed here.
runtime_alias() {
  local root=${1%/} leaf=$2 expected actual
  case "$leaf" in bin|sbin|lib|lib64) ;; *) return 1 ;; esac
  expected=$(realpath -e -- "$root/usr/$leaf") || return 1
  actual=$(realpath -e -- "$root/$leaf") || return 1
  [[ $expected == "$root/usr/"* && -d $expected && $actual == "$expected" ]]
}

host_init_from_status() {
  local line pid records=0
  local -a pids=()
  while IFS= read -r line; do
    [[ $line == NSpid:* ]] || continue
    records=$((records + 1))
    read -r -a pids <<<"${line#NSpid:}"
    [[ ${#pids[@]} -ge 2 ]] || return 1
    [[ ${pids[0]} != 1 && ${pids[-1]} == 1 ]] || return 1
    for pid in "${pids[@]}"; do
      [[ $pid =~ ^[1-9][0-9]*$ ]] || return 1
    done
  done
  [[ $records == 1 ]] || return 1
  printf '%s\n' "${pids[0]}"
}

# Called by the UID 0 namespace init before dropping to the ordinary user.
# Keep the selected program name for multicall binaries. A symlink via the
# host's alternatives directory would be missing inside the private root.
runtime_program() {
  local root=$1 name=$2 path selected= target link directory mode depth
  local -a locations=(bin)
  case "$name" in
    chroot|setpriv) locations+=(sbin) ;;
    python3|env) ;;
    *) return 1 ;;
  esac
  root=$(realpath -e -- "$root/usr") || return 1
  for directory in "${locations[@]}"; do
    path=$root/$directory/$name
    [[ -e $path || -L $path ]] || continue
    target=$path
    for ((depth=0; depth<12; ++depth)); do
      directory=$(realpath -e -- "${target%/*}") || return 1
      [[ $directory == "$root"/* ]] || return 1
      target=$directory/${target##*/}
      while :; do
        mode=$(stat -c '%a' -- "$directory") || return 1
        [[ -d $directory && $(stat -c '%u' -- "$directory") == "$EUID" && $mode =~ ^[0-7]{3,4}$ ]] || return 1
        (( (8#$mode & 0022) == 0 )) || return 1
        [[ $directory != "$root" ]] || break
        directory=${directory%/*}
      done
      [[ -L $target ]] || break
      link=$(readlink -- "$target") || return 1
      [[ $link == /* ]] || link=${target%/*}/$link
      target=$(realpath -ms -- "$link") || return 1
      [[ $target == "$root"/* ]] || return 1
    done
    [[ ! -L $target && -f $target && -x $target && $target -ef $path ]] || return 1
    [[ $(stat -c '%u' -- "$target") == "$EUID" ]] || return 1
    mode=$(stat -c '%a' -- "$target") || return 1
    [[ $mode =~ ^[0-7]{3,4}$ ]] && (( (8#$mode & 0022) == 0 )) || return 1
    [[ -z $selected || $selected -ef $path ]] || return 1
    if [[ -z $selected ]]; then selected=$path; fi
  done
  [[ -n $selected ]] || return 1
  printf '%s\n' "$selected"
}
