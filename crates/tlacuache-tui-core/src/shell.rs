//! Safe shell escaping and command building

use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Shell type for generating appropriate escaping
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shell {
    /// POSIX sh-compatible (bash, zsh, dash, etc.)
    #[default]
    Posix,
    /// Fish shell
    Fish,
    /// PowerShell
    PowerShell,
    /// Windows cmd.exe
    Cmd,
    /// Nushell
    Nushell,
}

impl Shell {
    /// Detect escaping rules from the executable's file name.
    pub fn from_executable(path: impl AsRef<Path>) -> Self {
        match path.as_ref().file_name().and_then(OsStr::to_str) {
            Some("fish") => Self::Fish,
            Some("nu") => Self::Nushell,
            _ => Self::Posix,
        }
    }

    /// Change directory without recording the injected command in ignorespace history.
    pub fn sync_cd_command(&self, path: impl AsRef<Path>) -> String {
        match self {
            Self::Posix => format!(" cd -- {}", self.quote_path(path)),
            Self::Fish => {
                // Fish has no `cd --`; disambiguate a relative leading dash.
                let path = path.as_ref();
                let path = if path.to_string_lossy().starts_with('-') {
                    Path::new(".").join(path)
                } else {
                    path.to_path_buf()
                };
                format!(" cd {}", self.quote_path(path))
            }
            _ => format!(" {}", self.build_cd(path)),
        }
    }

    /// Get the default shell for the current platform
    pub fn default_for_platform() -> Self {
        #[cfg(windows)]
        {
            Shell::PowerShell
        }
        #[cfg(not(windows))]
        {
            Shell::Posix
        }
    }

    /// Get the shell name for display
    pub fn name(&self) -> &'static str {
        match self {
            Shell::Posix => "POSIX (bash/zsh/sh)",
            Shell::Fish => "fish",
            Shell::PowerShell => "PowerShell",
            Shell::Cmd => "cmd.exe",
            Shell::Nushell => "nushell",
        }
    }

    /// Get the typical executable name
    pub fn executable(&self) -> &'static str {
        match self {
            Shell::Posix => "bash",
            Shell::Fish => "fish",
            Shell::PowerShell => "pwsh",
            Shell::Cmd => "cmd.exe",
            Shell::Nushell => "nu",
        }
    }

    /// Quote a single argument for this shell
    pub fn quote_arg(&self, arg: &str) -> String {
        match self {
            Shell::Posix => quote_posix(arg),
            Shell::Fish => quote_fish(arg),
            Shell::PowerShell => quote_powershell(arg),
            Shell::Cmd => quote_cmd(arg),
            Shell::Nushell => quote_nushell(arg),
        }
    }

    /// Quote a path for this shell
    pub fn quote_path<P: AsRef<Path>>(&self, path: P) -> String {
        self.quote_arg(&path.as_ref().to_string_lossy())
    }

    /// Build a command line from program and arguments
    pub fn build_command(&self, program: &str, args: &[&str]) -> String {
        let mut parts = Vec::with_capacity(args.len() + 1);
        parts.push(self.quote_arg(program));
        for arg in args {
            parts.push(self.quote_arg(arg));
        }
        parts.join(" ")
    }

    /// Build a cd command
    pub fn build_cd<P: AsRef<Path>>(&self, path: P) -> String {
        let quoted = self.quote_path(path);
        match self {
            Shell::Posix | Shell::Fish | Shell::Nushell => format!("cd {}", quoted),
            Shell::PowerShell => format!("Set-Location {}", quoted),
            Shell::Cmd => format!("cd /d {}", quoted),
        }
    }

    /// Build a command to run in background
    pub fn build_background(&self, command: &str) -> String {
        match self {
            Shell::Posix => format!("{} &", command),
            Shell::Fish => format!("{} &", command),
            Shell::PowerShell => format!(
                "Start-Process -NoNewWindow -Command {}",
                self.quote_arg(command)
            ),
            Shell::Cmd => format!("start /b {}", command),
            Shell::Nushell => format!("{} &", command),
        }
    }
}

/// Decode a local file URI reported by OSC 7. Raw spaces and UTF-8 are accepted too.
pub fn parse_osc7(payload: &str) -> Option<PathBuf> {
    let uri = payload.strip_prefix("file://")?;
    let (host, path) = uri.split_once('/')?;
    let hostname = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    if !host.is_empty() && host != "localhost" && host != hostname.trim() {
        return None;
    }
    let bytes = format!("/{path}").into_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hi = char::from(*bytes.get(index + 1)?).to_digit(16)?;
            let lo = char::from(*bytes.get(index + 2)?).to_digit(16)?;
            decoded.push((hi * 16 + lo) as u8);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    if decoded.contains(&0) {
        return None;
    }
    #[cfg(unix)]
    let path = {
        use std::os::unix::ffi::OsStringExt;
        PathBuf::from(std::ffi::OsString::from_vec(decoded))
    };
    #[cfg(not(unix))]
    let path = PathBuf::from(String::from_utf8(decoded).ok()?);
    path.is_absolute().then_some(path)
}

/// Temporary startup files; unsupported shells need no integration.
pub fn integration_scripts(
    executable: &Path,
    directory: &Path,
    zdotdir: Option<&Path>,
) -> Vec<(&'static str, String)> {
    // Encode URI delimiters and terminal controls, retaining readable UTF-8.
    let osc7 = r#"
_tlacuache_osc7() {
    local value="$PWD" encoded= char code
    while [[ -n "$value" ]]; do
        char=${value%"${value#?}"}
        value=${value#?}
        case "$char" in
            '%'|' '|[[:cntrl:]])
                printf -v code '%02X' "'$char"
                encoded="$encoded%$code"
                ;;
            *) encoded="$encoded$char" ;;
        esac
    done
    printf '\033]7;file://%s%s\033\\' "${HOSTNAME:-${HOST:-localhost}}" "$encoded"
}
"#;
    match executable.file_name().and_then(OsStr::to_str) {
        Some("bash") => vec![(
            "bashrc",
            format!(
                r#"
[[ ! -f "$HOME/.bashrc" ]] || source "$HOME/.bashrc"
{osc7}
if [[ $(declare -p PROMPT_COMMAND 2>/dev/null) == 'declare -a'* ]]; then
    PROMPT_COMMAND+=(_tlacuache_osc7)
else
    PROMPT_COMMAND="${{PROMPT_COMMAND:+$PROMPT_COMMAND$'\n'}}_tlacuache_osc7"
fi
"#
            ),
        )],
        Some("zsh") => {
            let original = zdotdir
                .map(|p| Shell::Posix.quote_path(p))
                .unwrap_or_else(|| "\"$HOME\"".into());
            vec![
                (
                    ".zshenv",
                    format!(
                        r#"
ZDOTDIR={original}
[[ ! -f "$ZDOTDIR/.zshenv" ]] || source "$ZDOTDIR/.zshenv"
_tlacuache_user_zdotdir=$ZDOTDIR
ZDOTDIR={temporary}
"#,
                        temporary = Shell::Posix.quote_path(directory)
                    ),
                ),
                (
                    ".zshrc",
                    format!(
                        r#"
ZDOTDIR=$_tlacuache_user_zdotdir
unset _tlacuache_user_zdotdir
[[ ! -f "$ZDOTDIR/.zshrc" ]] || source "$ZDOTDIR/.zshrc"
{osc7}
autoload -Uz add-zsh-hook
add-zsh-hook precmd _tlacuache_osc7
"#
                    ),
                ),
            ]
        }
        Some("fish") => vec![(
            "init.fish",
            r#"
function _tlacuache_osc7 --on-event fish_prompt
    set -l encoded (string escape --style=url -- "$PWD")
    printf '\033]7;file://%s%s\033\\' "$hostname" "$encoded"
end
"#
            .into(),
        )],
        _ => Vec::new(),
    }
}

/// Quote a string for POSIX shells (bash, zsh, sh, etc.)
fn quote_posix(s: &str) -> String {
    if s.is_empty() {
        return "''".to_string();
    }

    // Check if the string needs quoting
    let needs_quote = s.chars().any(|c| {
        c.is_whitespace()
            || matches!(
                c,
                '|' | '&'
                    | ';'
                    | '('
                    | ')'
                    | '<'
                    | '>'
                    | '$'
                    | '`'
                    | '\\'
                    | '"'
                    | '\''
                    | '*'
                    | '?'
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | '~'
                    | '#'
                    | '='
                    | '%'
            )
    });

    if !needs_quote {
        return s.to_string();
    }

    // Use single quotes, escaping any single quotes inside
    let mut result = String::with_capacity(s.len() + 2);
    result.push('\'');
    for c in s.chars() {
        if c == '\'' {
            result.push_str("'\\''");
        } else {
            result.push(c);
        }
    }
    result.push('\'');
    result
}

/// Quote a string for fish shell
fn quote_fish(s: &str) -> String {
    if s.is_empty() {
        return "''".to_string();
    }

    let needs_quote = s.chars().any(|c| {
        c.is_whitespace()
            || matches!(
                c,
                '|' | '&'
                    | ';'
                    | '('
                    | ')'
                    | '<'
                    | '>'
                    | '$'
                    | '`'
                    | '\\'
                    | '"'
                    | '\''
                    | '*'
                    | '?'
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | '~'
                    | '#'
                    | '='
                    | ','
            )
    });

    if !needs_quote {
        return s.to_string();
    }

    // Fish uses single quotes, escaping with backslash
    let mut result = String::with_capacity(s.len() + 2);
    result.push('\'');
    for c in s.chars() {
        if c == '\'' || c == '\\' {
            result.push('\\');
        }
        result.push(c);
    }
    result.push('\'');
    result
}

/// Quote a string for PowerShell
fn quote_powershell(s: &str) -> String {
    if s.is_empty() {
        return "''".to_string();
    }

    // Check if quoting is needed
    let needs_quote = s.chars().any(|c| {
        c.is_whitespace()
            || matches!(
                c,
                '|' | '&'
                    | ';'
                    | '('
                    | ')'
                    | '<'
                    | '>'
                    | '$'
                    | '`'
                    | '"'
                    | '\''
                    | '*'
                    | '?'
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | ','
                    | '@'
                    | '#'
            )
    });

    if !needs_quote {
        return s.to_string();
    }

    // Use single quotes, doubling any single quotes
    let mut result = String::with_capacity(s.len() + 2);
    result.push('\'');
    for c in s.chars() {
        if c == '\'' {
            result.push('\'');
        }
        result.push(c);
    }
    result.push('\'');
    result
}

/// Quote a string for Windows cmd.exe
fn quote_cmd(s: &str) -> String {
    if s.is_empty() {
        return "\"\"".to_string();
    }

    // cmd.exe uses double quotes
    let needs_quote = s.chars().any(|c| {
        c.is_whitespace()
            || c == '"'
            || c == '^'
            || c == '&'
            || c == '|'
            || c == '<'
            || c == '>'
            || c == '%'
    });

    if !needs_quote {
        return s.to_string();
    }

    let mut result = String::with_capacity(s.len() + 2);
    result.push('"');
    for c in s.chars() {
        if c == '"' {
            result.push_str("\"\"");
        } else {
            result.push(c);
        }
    }
    result.push('"');
    result
}

/// Quote a string for Nushell
fn quote_nushell(s: &str) -> String {
    if s.is_empty() {
        return "''".to_string();
    }

    let needs_quote = s.chars().any(|c| {
        c.is_whitespace()
            || matches!(
                c,
                '|' | '&'
                    | ';'
                    | '('
                    | ')'
                    | '<'
                    | '>'
                    | '$'
                    | '`'
                    | '"'
                    | '\''
                    | '*'
                    | '?'
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | '~'
                    | '#'
                    | '='
                    | ','
            )
    });

    if !needs_quote {
        return s.to_string();
    }

    // Nushell uses single quotes, escaping with backslash
    let mut result = String::with_capacity(s.len() + 2);
    result.push('\'');
    for c in s.chars() {
        if c == '\'' || c == '\\' {
            result.push('\\');
        }
        result.push(c);
    }
    result.push('\'');
    result
}

/// Escape a string for use in a shell command (POSIX-style, for general use)
pub fn escape_for_shell(s: &str) -> String {
    Shell::Posix.quote_arg(s)
}

/// Escape a path for use in a shell command
pub fn escape_path_for_shell<P: AsRef<Path>>(path: P) -> String {
    Shell::Posix.quote_path(path)
}

/// Build a command line for the default shell
pub fn build_shell_command(program: &str, args: &[&str]) -> String {
    Shell::default_for_platform().build_command(program, args)
}

/// Split a command line into program and arguments (POSIX-style parsing)
pub fn parse_shell_command(cmd: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_single_quote = false;
    let mut in_double_quote = false;
    let mut escaped = false;
    let chars: Vec<char> = cmd.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];

        if escaped {
            current.push(c);
            escaped = false;
        } else if c == '\\' && !in_single_quote {
            escaped = true;
        } else if c == '\'' && !in_double_quote {
            in_single_quote = !in_single_quote;
        } else if c == '"' && !in_single_quote {
            in_double_quote = !in_double_quote;
        } else if c.is_whitespace() && !in_single_quote && !in_double_quote {
            if !current.is_empty() {
                args.push(current);
                current = String::new();
            }
        } else {
            current.push(c);
        }
        i += 1;
    }

    if !current.is_empty() {
        args.push(current);
    }

    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_shell_by_executable_name() {
        for name in ["bash", "/bin/zsh", "sh", "/usr/bin/dash", "unknown"] {
            assert_eq!(Shell::from_executable(name), Shell::Posix);
        }
        assert_eq!(Shell::from_executable("/usr/bin/fish"), Shell::Fish);
        assert_eq!(Shell::from_executable("nu"), Shell::Nushell);
    }

    #[test]
    fn sync_commands_quote_difficult_paths() {
        for (path, posix, fish) in [
            ("/a b", " cd -- '/a b'", " cd '/a b'"),
            ("/a'b", " cd -- '/a'\\''b'", " cd '/a\\'b'"),
            ("/$HOME", " cd -- '/$HOME'", " cd '/$HOME'"),
            ("-inicial", " cd -- -inicial", " cd ./-inicial"),
            ("/México/ñ", " cd -- /México/ñ", " cd /México/ñ"),
        ] {
            assert_eq!(Shell::Posix.sync_cd_command(path), posix);
            assert_eq!(Shell::Fish.sync_cd_command(path), fish);
        }
    }

    #[test]
    fn osc7_accepts_only_absolute_local_file_uris() {
        let hostname = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap();
        for host in ["", "localhost", hostname.trim()] {
            assert_eq!(
                parse_osc7(&format!("file://{host}/tmp")),
                Some(PathBuf::from("/tmp"))
            );
        }
        for uri in [
            "https://localhost/tmp",
            "file://remote.invalid/tmp",
            "file:relative",
            "file://localhost",
            "file://relative/path",
            "file:///bad%",
            "file:///bad%GG",
            "file:///bad%00",
        ] {
            assert_eq!(parse_osc7(uri), None, "{uri}");
        }
    }

    #[test]
    fn osc7_decodes_bytes_and_retains_semicolons_and_raw_utf8() {
        assert_eq!(
            parse_osc7("file:///a%20b/%C3%A1;%27%24%25/-inicial"),
            Some(PathBuf::from("/a b/á;'$%/-inicial"))
        );
        assert_eq!(
            parse_osc7("file://localhost/a b/á;ñ"),
            Some(PathBuf::from("/a b/á;ñ"))
        );
        assert_eq!(
            parse_osc7("file:///a%0Ab%1B"),
            Some(PathBuf::from("/a\nb\x1b"))
        );
    }

    #[test]
    fn test_quote_posix_simple() {
        assert_eq!(quote_posix("hello"), "hello");
        assert_eq!(quote_posix("hello world"), "'hello world'");
        assert_eq!(quote_posix("file.txt"), "file.txt");
    }

    #[test]
    fn test_quote_posix_special_chars() {
        assert_eq!(quote_posix("file$name"), "'file$name'");
        assert_eq!(quote_posix("file`name"), "'file`name'");
        assert_eq!(quote_posix("file\"name"), "'file\"name'");
        assert_eq!(quote_posix("file'name"), "'file'\\''name'");
        assert_eq!(quote_posix("a b c"), "'a b c'");
    }

    #[test]
    fn test_quote_posix_empty() {
        assert_eq!(quote_posix(""), "''");
    }

    #[test]
    fn test_quote_powershell() {
        assert_eq!(quote_powershell("hello"), "hello");
        assert_eq!(quote_powershell("hello world"), "'hello world'");
        assert_eq!(quote_powershell("file'name"), "'file''name'");
    }

    #[test]
    fn test_quote_cmd() {
        assert_eq!(quote_cmd("hello"), "hello");
        assert_eq!(quote_cmd("hello world"), "\"hello world\"");
        assert_eq!(quote_cmd("file\"name"), "\"file\"\"name\"");
    }

    #[test]
    fn test_shell_build_command() {
        let shell = Shell::Posix;
        assert_eq!(shell.build_command("ls", &["-la", "/home"]), "ls -la /home");
        assert_eq!(
            shell.build_command("cp", &["file one.txt", "file two.txt"]),
            "cp 'file one.txt' 'file two.txt'"
        );
    }

    #[test]
    fn test_shell_cd() {
        let shell = Shell::Posix;
        assert_eq!(shell.build_cd("/home/user"), "cd /home/user");

        let shell = Shell::PowerShell;
        assert_eq!(shell.build_cd("C:\\Users"), "Set-Location C:\\Users");
    }

    #[test]
    fn test_parse_shell_command() {
        let args = parse_shell_command("ls -la /home");
        assert_eq!(args, vec!["ls", "-la", "/home"]);

        let args = parse_shell_command("cp 'file one.txt' 'file two.txt'");
        assert_eq!(args, vec!["cp", "file one.txt", "file two.txt"]);

        let args = parse_shell_command(r#"echo "hello world""#);
        assert_eq!(args, vec!["echo", "hello world"]);
    }

    #[test]
    fn test_default_shell() {
        let shell = Shell::default_for_platform();
        #[cfg(windows)]
        assert_eq!(shell, Shell::PowerShell);
        #[cfg(not(windows))]
        assert_eq!(shell, Shell::Posix);
    }
}
