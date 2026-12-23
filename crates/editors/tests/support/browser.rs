//! A real browser, driven through `chromedriver` over the WebDriver protocol. Nothing
//! here sleeps: a find waits in the browser until the element is there.

use std::{
    env, fs,
    io::{BufRead, BufReader},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::Duration,
};

use serde_json::{Value, json};
use ureq::Agent;

/// How long a find waits for an element.
const WAIT: Duration = Duration::from_secs(10);

pub struct Browser {
    driver: Child,
    /// The driver and the browser keep their files here.
    files: PathBuf,
    http: Agent,
    /// The URL of the driver, and then of the session.
    session: String,
}

impl Browser {
    pub fn start() -> Self {
        let home = env::var_os("HOME").expect("HOME is set");
        let installed = PathBuf::from(home).join(".cache/palimpsest/chrome");
        let [driver, shell] = ["chromedriver", "chrome-headless-shell"].map(|name| {
            let program = installed.join(format!("{name}-linux-arm64/{name}"));
            assert!(
                program.is_file(),
                "the browser test needs {}: run scripts/ci-install.sh",
                program.display()
            );
            program
        });

        let files = Command::new("mktemp").arg("-d").output().unwrap().stdout;
        let files = PathBuf::from(String::from_utf8(files).unwrap().trim_end());
        assert!(files.is_dir(), "mktemp made no directory");
        let driver = Command::new(driver)
            .arg(format!("--port={}", port_for_driver()))
            .env("TMPDIR", &files)
            .stdout(Stdio::piped())
            .spawn()
            .expect("chromedriver starts");
        let http = Agent::config_builder()
            .http_status_as_error(false) // so that an error's text can be read
            .proxy(None) // never the one in the environment
            .timeout_global(Some(3 * WAIT))
            .build();
        // Made first, so that a panic below stops the driver.
        let mut browser = Self {
            driver,
            files,
            http: http.into(),
            session: String::new(),
        };

        let stdout = browser.driver.stdout.as_mut().expect("it is piped");
        let port = BufReader::new(stdout).lines().find_map(|line| {
            let line = line.unwrap();
            let (_, port) = line.split_once("started successfully on port ")?;
            Some(port.trim_end_matches('.').to_owned())
        });
        browser.session = format!("http://127.0.0.1:{}", port.expect("chromedriver starts"));

        // CI is assumed to run as root in a container. In such a one Chrome did not start
        // with its sandbox, and /dev/shm is small. The browser opens only the test's page.
        // The driver waits only for the end of the browser's main process. One of its own for
        // the network could write its cache later, and make the removed directory again.
        let network = "--enable-features=NetworkServiceInProcess2";
        let options = json!({
            "binary": shell,
            "args": ["--headless", "--no-sandbox", "--disable-dev-shm-usage", network],
        });
        let capabilities = json!({
            "goog:chromeOptions": options,
            "timeouts": { "implicit": WAIT.as_millis() as u64 },
        });
        let session = browser.post(
            "/session",
            json!({ "capabilities": { "alwaysMatch": capabilities } }),
        );
        let id = session["sessionId"].as_str().expect("a session has an ID");
        browser.session += &format!("/session/{id}");
        browser
    }

    pub fn open(&self, url: &str) {
        self.post("/url", json!({ "url": url }));
    }

    /// Clicks the link with this text.
    pub fn click_link(&self, text: &str) {
        let link = self.find(&format!("//a[normalize-space()='{text}']"));
        self.post(&format!("/element/{link}/click"), json!({}));
    }

    /// Waits until the element at `xpath` has exactly this text.
    pub fn see(&self, xpath: &str, text: &str) {
        self.find(&format!("{xpath}[normalize-space()='{text}']"));
    }

    /// The driver's ID of the first element at `xpath`. Fails with `xpath` if there is
    /// none in time, so no test can see in this way that something is absent.
    fn find(&self, xpath: &str) -> String {
        let found = self.post("/element", json!({ "using": "xpath", "value": xpath }));
        let id = found.as_object().and_then(|found| found.values().next());
        id.and_then(Value::as_str)
            .expect("an element has an ID")
            .to_owned()
    }

    fn post(&self, command: &str, body: Value) -> Value {
        let mut answer = self
            .http
            .post(format!("{}{command}", self.session))
            .send_json(&body)
            .unwrap_or_else(|error| panic!("{command} {body}: {error}"));
        let status = answer.status();
        let mut answer: Value = answer.body_mut().read_json().unwrap();
        let value = answer["value"].take();
        assert!(
            status.is_success(),
            "{command} {body}: {}",
            value["message"]
        );
        value
    }
}

/// The driver's port. Told to find one itself, it takes one that is free on `::1`, and ends
/// if that is not free on 127.0.0.1. After a connection that the listening side closed first,
/// Linux gives the port on 127.0.0.1 for 60 s only to who asks for it by its number.
fn port_for_driver() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let client = TcpStream::connect(address).unwrap();
    drop(listener.accept().unwrap());
    drop(client);
    address.port()
}

impl Drop for Browser {
    fn drop(&mut self) {
        // This ends the browser; killing the driver alone does not.
        _ = self.http.delete(&self.session).call();
        _ = self.driver.kill();
        _ = self.driver.wait();
        _ = fs::remove_dir_all(&self.files);
    }
}
