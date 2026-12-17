# bash completion for ai-image-model (installed to /etc/bash_completion.d/ by install-cli.sh, README ComfyUI "Switch the image model")
_ai_image_model() {
    local cur prev words cword
    _init_completion 2>/dev/null || { cur=${COMP_WORDS[COMP_CWORD]}; prev=${COMP_WORDS[COMP_CWORD-1]}; cword=$COMP_CWORD; words=("${COMP_WORDS[@]}"); }
    local reg=${AI_IMAGE_REPO:-/home/ai/HomeLab-AI-Server}/Docker/ComfyUI/models.json
    if [[ $cword -eq 1 ]]; then
        COMPREPLY=($(compgen -W "list show set test refresh --help" -- "$cur"))
        return
    fi
    case ${words[1]} in
        set|test)
            if [[ $cword -eq 2 ]]; then
                COMPREPLY=($(compgen -W "generate edit" -- "$cur"))
            elif [[ ${words[1]} == set && $cword -eq 3 ]]; then
                local names
                names=$(python3 -c 'import json,sys; r=json.load(open(sys.argv[1])); print(" ".join(n for n,m in r.items() if sys.argv[2] in m))' "$reg" "${words[2]}" 2>/dev/null)
                COMPREPLY=($(compgen -W "$names" -- "$cur"))
            fi
            ;;
    esac
}
complete -F _ai_image_model ai-image-model
