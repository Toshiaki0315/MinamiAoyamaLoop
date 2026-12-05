//! Real [`LlmClient`] backed by the macOS 27 `fm` CLI (`fm respond`).

use super::{LlmClient, LlmError, LlmRequest};
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Exit status `fm` uses when the Legal Notice & Terms have not been agreed.
pub const FM_EXIT_LICENSE_NOT_AGREED: i32 = 69;
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandOutput {
    pub status: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Runs an external program. Abstracted so `FmClient` can be tested offline.
pub trait CommandRunner: Send + Sync {
    fn run(&self, program: &str, args: &[String], timeout: Duration)
        -> Result<CommandOutput, LlmError>;
}

/// Runs processes with `std::process::Command`, killing them on timeout.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemCommandRunner;

impl CommandRunner for SystemCommandRunner {
    fn run(
        &self,
        program: &str,
        args: &[String],
        timeout: Duration,
    ) -> Result<CommandOutput, LlmError> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| spawn_error(program, e))?;
        let stdout = read_in_background(child.stdout.take());
        let stderr = read_in_background(child.stderr.take());
        let status = wait_with_timeout(&mut child, timeout)?;
        Ok(CommandOutput { status, stdout: join_reader(stdout), stderr: join_reader(stderr) })
    }
}

const POLL_INTERVAL: Duration = Duration::from_millis(20);

fn spawn_error(program: &str, error: std::io::Error) -> LlmError {
    if error.kind() == std::io::ErrorKind::NotFound {
        return LlmError::Unavailable(format!("`{program}` command not found"));
    }
    LlmError::Failed { status: None, stderr: error.to_string() }
}

fn read_in_background<T: Read + Send + 'static>(pipe: Option<T>) -> JoinHandle<String> {
    thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    })
}

fn join_reader(handle: JoinHandle<String>) -> String {
    handle.join().unwrap_or_default()
}

fn wait_with_timeout(child: &mut Child, timeout: Duration) -> Result<Option<i32>, LlmError> {
    let deadline = Instant::now() + timeout;
    loop {
        let polled = child
            .try_wait()
            .map_err(|e| LlmError::Failed { status: None, stderr: e.to_string() })?;
        if let Some(status) = polled {
            return Ok(status.code());
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(LlmError::Timeout(timeout));
        }
        thread::sleep(POLL_INTERVAL);
    }
}

/// Builds the argument list for `fm respond`.
pub fn build_respond_args(request: &LlmRequest, greedy: bool) -> Vec<String> {
    let mut args = vec!["respond".to_string(), "--no-stream".to_string()];
    if greedy {
        args.push("--greedy".into());
    }
    if let Some(instructions) = &request.instructions {
        args.extend(["--instructions".into(), instructions.clone()]);
    }
    if let Some(schema) = &request.schema {
        args.extend(["--schema".into(), schema.clone()]);
    }
    // `--` stops option parsing so prompts starting with '-' are safe.
    args.extend(["--".into(), request.prompt.clone()]);
    args
}

/// Removes ANSI escape sequences (fm colours its error output).
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        if chars.peek() == Some(&'[') {
            chars.next();
            // CSI sequence ends with a byte in the range '@'..='~'.
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct FmClient<R: CommandRunner = SystemCommandRunner> {
    runner: R,
    program: String,
    timeout: Duration,
    greedy: bool,
}

impl FmClient<SystemCommandRunner> {
    pub fn system() -> Self {
        Self::with_runner(SystemCommandRunner)
    }
}

impl<R: CommandRunner> FmClient<R> {
    pub fn with_runner(runner: R) -> Self {
        Self { runner, program: "fm".to_string(), timeout: DEFAULT_TIMEOUT, greedy: false }
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn greedy(mut self, greedy: bool) -> Self {
        self.greedy = greedy;
        self
    }

    pub fn program(mut self, program: impl Into<String>) -> Self {
        self.program = program.into();
        self
    }
}

impl<R: CommandRunner> LlmClient for FmClient<R> {
    fn respond(&self, request: &LlmRequest) -> Result<String, LlmError> {
        let args = build_respond_args(request, self.greedy);
        let output = self.runner.run(&self.program, &args, self.timeout)?;
        interpret_output(output)
    }
}

fn interpret_output(output: CommandOutput) -> Result<String, LlmError> {
    if output.status == Some(FM_EXIT_LICENSE_NOT_AGREED) {
        return Err(LlmError::Unavailable(
            "fm の利用規約に未同意です。ターミナルで `sudo fm license` を実行してください".into(),
        ));
    }
    if output.status != Some(0) {
        let stderr = strip_ansi(&output.stderr).trim().to_string();
        return Err(LlmError::Failed { status: output.status, stderr });
    }
    let text = output.stdout.trim();
    if text.is_empty() {
        return Err(LlmError::InvalidResponse("empty response".into()));
    }
    Ok(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeRunner {
        output: Mutex<Option<Result<CommandOutput, LlmError>>>,
        calls: Mutex<Vec<(String, Vec<String>, Duration)>>,
    }

    impl FakeRunner {
        fn returning(result: Result<CommandOutput, LlmError>) -> Self {
            Self { output: Mutex::new(Some(result)), calls: Mutex::default() }
        }
    }

    impl CommandRunner for &FakeRunner {
        fn run(
            &self,
            program: &str,
            args: &[String],
            timeout: Duration,
        ) -> Result<CommandOutput, LlmError> {
            self.calls.lock().unwrap().push((program.into(), args.to_vec(), timeout));
            self.output.lock().unwrap().take().expect("runner called twice")
        }
    }

    fn ok(stdout: &str) -> Result<CommandOutput, LlmError> {
        Ok(CommandOutput { status: Some(0), stdout: stdout.into(), stderr: String::new() })
    }

    #[test]
    fn args_for_plain_prompt() {
        let args = build_respond_args(&LlmRequest::new("こんにちは"), false);
        assert_eq!(args, vec!["respond", "--no-stream", "--", "こんにちは"]);
    }

    #[test]
    fn args_include_instructions_schema_and_greedy() {
        let req = LlmRequest::new("-starts with dash")
            .with_instructions("be terse")
            .with_schema(r#"{"type":"object"}"#);
        let args = build_respond_args(&req, true);
        assert_eq!(
            args,
            vec![
                "respond",
                "--no-stream",
                "--greedy",
                "--instructions",
                "be terse",
                "--schema",
                r#"{"type":"object"}"#,
                "--",
                "-starts with dash",
            ]
        );
    }

    #[test]
    fn strip_ansi_removes_colour_codes() {
        assert_eq!(strip_ansi("\x1b[38;2;255;107;128mWARN\x1b[0m done"), "WARN done");
        assert_eq!(strip_ansi("plain"), "plain");
    }

    #[test]
    fn respond_returns_trimmed_stdout() {
        let runner = FakeRunner::returning(ok("  霧の南青山。\n"));
        let client = FmClient::with_runner(&runner).timeout(Duration::from_secs(5));
        let out = client.respond(&LlmRequest::new("describe")).unwrap();
        assert_eq!(out, "霧の南青山。");
        let calls = runner.calls.lock().unwrap();
        assert_eq!(calls[0].0, "fm");
        assert_eq!(calls[0].2, Duration::from_secs(5));
    }

    #[test]
    fn license_not_agreed_maps_to_unavailable() {
        let runner = FakeRunner::returning(Ok(CommandOutput {
            status: Some(FM_EXIT_LICENSE_NOT_AGREED),
            stdout: String::new(),
            stderr: "\x1b[31mYOU HAVE NOT AGREED\x1b[0m".into(),
        }));
        let err = FmClient::with_runner(&runner).respond(&LlmRequest::new("x")).unwrap_err();
        assert!(matches!(err, LlmError::Unavailable(ref m) if m.contains("sudo fm license")));
    }

    #[test]
    fn non_zero_exit_maps_to_failed_with_clean_stderr() {
        let runner = FakeRunner::returning(Ok(CommandOutput {
            status: Some(1),
            stdout: String::new(),
            stderr: "\x1b[31mboom\x1b[0m\n".into(),
        }));
        let err = FmClient::with_runner(&runner).respond(&LlmRequest::new("x")).unwrap_err();
        assert_eq!(err, LlmError::Failed { status: Some(1), stderr: "boom".into() });
    }

    #[test]
    fn empty_stdout_is_invalid_response() {
        let runner = FakeRunner::returning(ok("   \n"));
        let err = FmClient::with_runner(&runner).respond(&LlmRequest::new("x")).unwrap_err();
        assert!(matches!(err, LlmError::InvalidResponse(_)));
    }

    #[test]
    fn runner_errors_propagate() {
        let runner = FakeRunner::returning(Err(LlmError::Timeout(Duration::from_secs(1))));
        let err = FmClient::with_runner(&runner).respond(&LlmRequest::new("x")).unwrap_err();
        assert_eq!(err, LlmError::Timeout(Duration::from_secs(1)));
    }

    #[test]
    fn system_runner_captures_stdout() {
        let out = SystemCommandRunner
            .run("sh", &["-c".into(), "printf hello; printf err >&2".into()], DEFAULT_TIMEOUT)
            .unwrap();
        assert_eq!(out, CommandOutput { status: Some(0), stdout: "hello".into(), stderr: "err".into() });
    }

    #[test]
    fn system_runner_reports_exit_status() {
        let out = SystemCommandRunner
            .run("sh", &["-c".into(), "exit 3".into()], DEFAULT_TIMEOUT)
            .unwrap();
        assert_eq!(out.status, Some(3));
    }

    #[test]
    fn system_runner_missing_program_is_unavailable() {
        let err = SystemCommandRunner
            .run("definitely-not-a-real-program-xyz", &[], DEFAULT_TIMEOUT)
            .unwrap_err();
        assert!(matches!(err, LlmError::Unavailable(_)));
    }

    #[test]
    fn system_runner_kills_on_timeout() {
        let started = std::time::Instant::now();
        let err = SystemCommandRunner
            .run("sh", &["-c".into(), "sleep 5".into()], Duration::from_millis(200))
            .unwrap_err();
        assert_eq!(err, LlmError::Timeout(Duration::from_millis(200)));
        assert!(started.elapsed() < Duration::from_secs(3));
    }
}
