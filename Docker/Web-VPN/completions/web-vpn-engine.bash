# bash completion for web-vpn-engine (installed to /etc/bash_completion.d/, README "Add a search engine")
_web_vpn_engine() {
    local cur prev words cword
    _init_completion 2>/dev/null || { cur=${COMP_WORDS[COMP_CWORD]}; prev=${COMP_WORDS[COMP_CWORD-1]}; cword=$COMP_CWORD; words=("${COMP_WORDS[@]}"); }
    local toml=engines.toml cmd=${words[1]}
    local profiles engines
    profiles=$(sed -n 's/^\[profiles\.\([^]]*\)\]/\1/p' "$toml" 2>/dev/null)
    engines=$(sed -n 's/^\[engines\.\([^]]*\)\]/\1/p' "$toml" 2>/dev/null)
    case $prev in
        --profile|-p) COMPREPLY=($(compgen -W "$profiles" -- "$cur")); return ;;
        --dir) COMPREPLY=($(compgen -d -- "$cur")); return ;;
        --query|-q) return ;;
    esac
    if [[ $cword -eq 1 ]]; then
        COMPREPLY=($(compgen -W "list available add remove render --help" -- "$cur"))
        return
    fi
    case $cmd in
        add) [[ $cur == -* || $cword -gt 2 ]] && COMPREPLY=($(compgen -W "--profile --query --dir" -- "$cur")) ;;
        remove) if [[ $cword -eq 2 ]]; then COMPREPLY=($(compgen -W "$engines" -- "$cur")); else COMPREPLY=($(compgen -W "--profile --dir" -- "$cur")); fi ;;
        list) COMPREPLY=($(compgen -W "--all --dir" -- "$cur")) ;;
        render) COMPREPLY=($(compgen -W "--print --dir" -- "$cur")) ;;
    esac
}
complete -F _web_vpn_engine web-vpn-engine
