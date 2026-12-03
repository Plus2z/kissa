# Kissa Shell Integration for Zsh
# Injects OSC 133 semantic markers (A/B/C/D) via precmd and preexec hooks.

if [[ -z "$__KISSA_ZSH_INTEGRATED" ]]; then
  export __KISSA_ZSH_INTEGRATED=1
  setopt PROMPT_SUBST

  export CLICOLOR=1
  export COLORTERM=truecolor
  export LESS="-FRX"
  export PAGER="less -FRX"
  export MANPAGER="less -FRX"

  __kissa_last_exit=0
  __kissa_cmd_executed=0

  # Capture command exit status first before prompt frameworks (Starship / OMZ / p10k) alter $?
  __kissa_capture_exit() {
    __kissa_last_exit=$?
  }

  __kissa_preexec() {
    __kissa_cmd_executed=1
    printf '\033]133;C\007'
  }

  __kissa_precmd() {
    local ec="${__kissa_last_exit:-$?}"
    if [[ $__kissa_cmd_executed -eq 1 ]]; then
      printf '\033]133;D;%s\007' "$ec"
      __kissa_cmd_executed=0
    fi
    printf '\033]133;A;%s\007' "$PWD"
    case "$PS1" in
      *"]133;B"*) ;;
      *) PS1="$PS1"$'%{\e]133;B\a%}' ;;
    esac
  }

  autoload -Uz add-zsh-hook
  add-zsh-hook precmd __kissa_precmd
  add-zsh-hook preexec __kissa_preexec

  # Ensure exit-code capture runs at the very beginning of precmd_functions
  typeset -ga precmd_functions
  precmd_functions=(__kissa_capture_exit ${precmd_functions:#__kissa_capture_exit})

  case "$PS1" in
    *"]133;B"*) ;;
    *) PS1="$PS1"$'%{\e]133;B\a%}' ;;
  esac
fi
