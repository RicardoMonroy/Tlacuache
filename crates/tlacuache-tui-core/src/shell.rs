//! Safe shell escaping and command building

use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::path::Path;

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
            Shell::PowerShell => format!("Start-Process -NoNewWindow -Command {}", self.quote_arg(command)),
            Shell::Cmd => format!("start /b {}", command),
            Shell::Nushell => format!("{} &", command),
        }
    }

    /// Get the prompt command for OSC 7 (directory tracking)
    pub fn osc7_prompt_command(&self) -> String {
        match self {
            Shell::Posix => r#"printf '\e]7;file://%s\e\\' "$PWD""#.to_string(),
            Shell::Fish => r#"printf '\e]7;file://%s\e\\' (pwd)"#.to_string(),
            Shell::PowerShell => r#"printf '\e]7;file://%s\e\\' $PWD.Path"#.to_string(),
            Shell::Cmd => r#"echo \e]7;file://%CD%\e\\"#.to_string(),
            Shell::Nushell => r#"print -r (ansi e]7;file://($env.PWD)e\\)"#.to_string(),
        }
    }

    /// Get shell initialization script for directory tracking
    pub fn init_script(&self) -> String {
        match self {
            Shell::Posix => {
                r#"
# Tlacuache TUI directory tracking
_tlacuache_osc7() {
    printf '\e]7;file://%s\e\\' "$PWD"
}
if [[ -n "$PROMPT_COMMAND" ]]; then
    PROMPT_COMMAND="_tlacuache_osc7; $PROMPT_COMMAND"
else
    PROMPT_COMMAND="_tlacuache_osc7"
fi
"#.to_string()
            }
            Shell::Fish => {
                r#"
# Tlacuache TUI directory tracking
function _tlacuache_osc7 --on-event fish_prompt
    printf '\e]7;file://%s\e\\' (pwd)
end
"#.to_string()
            }
            Shell::PowerShell => {
                r#"
# Tlacuache TUI directory tracking
function prompt {
    $host.UI.Write("`e]7;file://$($PWD.Path)`e\\")
    "PS> "
}
"#.to_string()
            }
            Shell::Cmd => {
                r#"
@echo off
REM Tlacuache TUI directory tracking not fully supported in cmd.exe
"#.to_string()
            }
            Shell::Nushell => {
                r#"
# Tlacuache TUI directory tracking
$env.PROMPT_COMMAND = {|| print -r (ansi e]7;file://($env.PWD)e\\) }
"#.to_string()
            }
        }
    }
}

/// Quote a string for POSIX shells (bash, zsh, sh, etc.)
fn quote_posix(s: &str) -> String {
    if s.is_empty() {
        return "''".to_string();
    }

    // Check if the string needs quoting
    let needs_quote = s.chars().any(|c| {
        c.is_whitespace() || matches!(c, '|' | '&' | ';' | '(' | ')' | '<' | '>' | '$' | '`' | '\\' | '"' | '\'' | '*' | '?' | '[' | ']' | '{' | '}' | '~' | '#' | '=' | '%')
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
        c.is_whitespace() || matches!(c, '|' | '&' | ';' | '(' | ')' | '<' | '>' | '$' | '`' | '\\' | '"' | '\'' | '*' | '?' | '[' | ']' | '{' | '}' | '~' | '#' | '=' | ',')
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
        c.is_whitespace() || matches!(c, '|' | '&' | ';' | '(' | ')' | '<' | '>' | '$' | '`' | '"' | '\'' | '*' | '?' | '[' | ']' | '{' | '}' | ',' | '@' | '#')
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
    let needs_quote = s.chars().any(|c| c.is_whitespace() || c == '"' || c == '^' || c == '&' || c == '|' || c == '<' || c == '>' || c == '%');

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
        c.is_whitespace() || matches!(c, '|' | '&' | ';' | '(' | ')' | '<' | '>' | '$' | '`' | '"' | '\'' | '*' | '?' | '[' | ']' | '{' | '}' | '~' | '#' | '=' | ',')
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
        assert_eq!(shell.build_command("cp", &["file one.txt", "file two.txt"]), "cp 'file one.txt' 'file two.txt'");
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