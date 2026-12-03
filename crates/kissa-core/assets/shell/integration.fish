# Kissa Shell Integration for Fish
# Injects OSC 133 semantic markers (A/B/C/D) via fish event handlers and prompt wrapper.

if not set -q __KISSA_FISH_INTEGRATED
    set -gx __KISSA_FISH_INTEGRATED 1

    set -gx CLICOLOR 1
    set -gx COLORTERM truecolor
    set -gx LESS "-FRX"
    set -gx PAGER "less -FRX"
    set -gx MANPAGER "less -FRX"

    function __kissa_preexec --on-event fish_preexec
        printf '\033]133;C\007'
    end

    function __kissa_postexec --on-event fish_postexec
        printf '\033]133;D;%s\007' $status
    end

    function __kissa_restore_status
        return $argv[1]
    end

    if functions -q fish_prompt
        functions -c fish_prompt __kissa_orig_fish_prompt
    end

    function fish_prompt
        set -l __kissa_ec $status
        printf '\033]133;A;%s\007' "$PWD"
        if functions -q __kissa_orig_fish_prompt
            __kissa_restore_status $__kissa_ec
            __kissa_orig_fish_prompt
        else
            printf '%s> ' (prompt_pwd)
        end
        printf '\033]133;B\007'
    end
end
