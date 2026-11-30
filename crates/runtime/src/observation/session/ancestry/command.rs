use super::super::super::uuid;
use super::LaunchRole;

pub(super) struct Invocation {
    pub role: LaunchRole,
    pub thread: Option<String>,
    pub cd: Option<String>,
    pub workdir: Option<String>,
    pub override_home: bool,
    pub json: bool,
}

enum Token {
    Word(String),
    And,
    Redirect { needs_target: bool },
}

pub(super) fn invocation(command: &str) -> Option<Invocation> {
    if command.is_empty() || command.len() > 64 * 1024 || command.contains("[redacted") {
        return None;
    }
    parse(command, false)
}

fn tokenize(command: &str) -> Option<Vec<Token>> {
    let mut input = command.trim_end().chars().peekable();
    let mut quote = None;
    let mut word = None;
    let mut tokens = Vec::new();
    while let Some(ch) = input.next() {
        if ch.is_control() && !matches!(ch, '\t' | '\n') {
            return None;
        }
        match (quote, ch) {
            (Some(active), ch) if active == ch => quote = None,
            (Some('\''), ch) => word.get_or_insert_with(String::new).push(ch),
            (_, '\\') => {
                let next = *input.peek()?;
                if quote == Some('"') && !matches!(next, '"' | '\\' | '$' | '`' | '\n') {
                    word.get_or_insert_with(String::new).push(ch);
                } else {
                    input.next();
                    if next != '\n' {
                        word.get_or_insert_with(String::new).push(next);
                    }
                }
            }
            (_, '$' | '`') => return None,
            (Some(_), ch) => word.get_or_insert_with(String::new).push(ch),
            (None, '"' | '\'') => {
                quote = Some(ch);
                word.get_or_insert_with(String::new);
            }
            (None, ' ' | '\t') => tokens.extend(word.take().map(Token::Word)),
            (None, '&') if input.next_if_eq(&'&').is_some() => {
                tokens.extend(word.take().map(Token::Word));
                tokens.push(Token::And);
            }
            (None, '<' | '>') => {
                // A preceding 0, 1 or 2 without whitespace is a file descriptor.
                if !matches!(word.as_deref(), Some("0" | "1" | "2")) {
                    tokens.extend(word.take().map(Token::Word));
                }
                word = None;
                if ch == '>' {
                    input.next_if_eq(&'>');
                }
                if matches!(input.peek(), Some('<' | '>')) {
                    return None;
                }
                let needs_target = input.next_if_eq(&'&').is_none();
                if !needs_target && !matches!(input.next(), Some('0' | '1' | '2')) {
                    return None;
                }
                tokens.push(Token::Redirect { needs_target });
            }
            (None, '#') if word.is_none() => return None,
            (
                None,
                '\n' | '|' | '&' | ';' | '(' | ')' | '*' | '?' | '[' | ']' | '{' | '}' | '~',
            ) => {
                return None;
            }
            (None, ch) => word.get_or_insert_with(String::new).push(ch),
        }
    }
    if quote.is_some() {
        return None;
    }
    tokens.extend(word.map(Token::Word));
    Some(tokens)
}

fn words(tokens: &[Token]) -> Option<Vec<&str>> {
    let mut words = Vec::new();
    let mut tokens = tokens.iter();
    while let Some(token) = tokens.next() {
        match token {
            Token::Word(word) => words.push(word.as_str()),
            Token::And => return None,
            Token::Redirect { needs_target: true } => match tokens.next()? {
                Token::Word(target) if !target.is_empty() => {}
                _ => return None,
            },
            Token::Redirect {
                needs_target: false,
            } => {}
        }
    }
    Some(words)
}

fn parse(command: &str, wrapped: bool) -> Option<Invocation> {
    let tokens = tokenize(command)?;
    let mut cd = None;
    let mut body = tokens.as_slice();
    if let Some(and) = tokens.iter().position(|token| matches!(token, Token::And)) {
        let directory = match &tokens[..and] {
            [Token::Word(cd), Token::Word(directory)] if cd == "cd" => directory,
            [Token::Word(cd), Token::Word(end), Token::Word(directory)]
                if cd == "cd" && end == "--" =>
            {
                directory
            }
            _ => return None,
        };
        if directory.is_empty() || directory.starts_with('-') {
            return None;
        }
        cd = Some(directory.clone());
        body = &tokens[and + 1..];
    }
    let args = words(body)?;
    let mut args = args.into_iter().peekable();
    let first = args.next()?;
    let executable = first.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
    if !wrapped && matches!(executable.as_str(), "bash" | "bash.exe") {
        if !matches!(args.next()?, "-c" | "-lc" | "-cl") {
            return None;
        }
        let mut launch = parse(args.next()?, true)?;
        if args.next().is_some() || (launch.cd.is_some() && cd.is_some()) {
            return None;
        }
        launch.cd = launch.cd.or(cd);
        return Some(launch);
    }
    let override_home = first.starts_with("CODEX_HOME=");
    let executable = if override_home {
        args.next()?
            .rsplit(['/', '\\'])
            .next()?
            .to_ascii_lowercase()
    } else {
        executable
    };
    if !matches!(executable.as_str(), "codex" | "codex.exe" | "codex.cmd") || args.next()? != "exec"
    {
        return None;
    }
    let mut launch = Invocation {
        role: LaunchRole::Fresh,
        thread: None,
        cd,
        workdir: None,
        override_home,
        json: false,
    };
    if args.next_if_eq(&"resume").is_some() {
        launch.role = LaunchRole::Resume;
    }
    let mut positional = Vec::new();
    let mut options = true;
    while let Some(word) = args.next() {
        if !options || word == "-" || !word.starts_with('-') {
            positional.push(word);
        } else if word == "--" {
            options = false;
        } else if matches!(
            word,
            "--json"
                | "--skip-git-repo-check"
                | "--dangerously-bypass-approvals-and-sandbox"
                | "--full-auto"
                | "--oss"
                | "--ignore-user-config"
                | "--ignore-rules"
        ) {
            launch.json |= word == "--json";
        } else {
            let (option, value) = word.split_once('=').map_or_else(
                || Some((word, args.next().filter(|value| !value.starts_with('-'))?)),
                Some,
            )?;
            if value.is_empty() {
                return None;
            }
            match option {
                "-C" | "--cd" if launch.workdir.is_none() => launch.workdir = Some(value.into()),
                "-m"
                | "--model"
                | "-c"
                | "--config"
                | "-p"
                | "--profile"
                | "-o"
                | "--output-last-message"
                | "-s"
                | "--sandbox"
                | "--color"
                | "--output-schema"
                | "--enable"
                | "--disable"
                | "-i"
                | "--image"
                | "--add-dir"
                | "--local-provider" => {}
                _ => return None,
            }
        }
    }
    match launch.role {
        LaunchRole::Fresh if positional.len() <= 1 => Some(launch),
        LaunchRole::Resume if positional.len() <= 2 => {
            launch.thread = Some(uuid(positional.first()?)?);
            Some(launch)
        }
        _ => None,
    }
}
