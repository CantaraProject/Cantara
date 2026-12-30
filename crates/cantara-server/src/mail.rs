//! Sending invitations, and the links that open an account.
//!
//! Over SMTP where the server is told how (`CANTARA_SMTP_*`), into a
//! directory as `.eml` files where it is told that instead
//! (`CANTARA_MAIL_DIR`), and not at all otherwise — then whoever invites is
//! shown the link to pass on, which is what happens anyway when sending fails,
//! an account is made without asking its address, and whoever runs the server
//! hands out the links for a new password.

use lettre::message::header::ContentType;
use lettre::message::{Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::config::MailConfig;
use crate::pages::escape;

pub enum Mailer {
    Off,
    Smtp {
        transport: AsyncSmtpTransport<Tokio1Executor>,
        from: Mailbox,
    },
    Directory {
        path: std::path::PathBuf,
        from: Mailbox,
    },
}

impl Mailer {
    pub fn new(config: &MailConfig) -> Result<Mailer, String> {
        let mailbox = |from: &str| {
            from.parse::<Mailbox>()
                .map_err(|error| format!("CANTARA_MAIL_FROM: {error}"))
        };
        Ok(match config {
            MailConfig::Off => Mailer::Off,
            MailConfig::Directory { path, from } => {
                std::fs::create_dir_all(path)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
                Mailer::Directory {
                    path: path.clone(),
                    from: mailbox(from)?,
                }
            }
            MailConfig::Smtp {
                host,
                port,
                security,
                username,
                password,
                from,
            } => {
                let builder = match security.as_str() {
                    "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(host),
                    "none" => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(
                        host,
                    )),
                    _ => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host),
                }
                .map_err(|error| format!("CANTARA_SMTP_HOST: {error}"))?
                .port(*port);
                let builder = match (username, password) {
                    (Some(username), Some(password)) => {
                        builder.credentials(Credentials::new(username.clone(), password.clone()))
                    }
                    _ => builder,
                };
                Mailer::Smtp {
                    transport: builder.build(),
                    from: mailbox(from)?,
                }
            }
        })
    }

    pub fn is_on(&self) -> bool {
        !matches!(self, Mailer::Off)
    }

    /// The link that makes an account.
    pub async fn confirm_account(&self, to: &str, server: &str, link: &str) -> Result<(), String> {
        self.with_link(
            to,
            &format!("Konto bei {server} bestätigen / Confirm your account at {server}"),
            [
                &format!(
                    "Mit dieser Adresse wurde ein Konto bei {server} angefragt. Dieser Link legt es an:"
                ),
                "Der Link gilt 24 Stunden. Warst du das nicht, ist nichts zu tun.",
            ],
            [
                &format!("An account at {server} was asked for with this address. This link creates it:"),
                "The link is valid for 24 hours. If that was not you, there is nothing to do.",
            ],
            link,
        )
        .await
    }

    /// The same request for an address that has an account.
    pub async fn account_exists(&self, to: &str, server: &str, link: &str) -> Result<(), String> {
        self.with_link(
            to,
            &format!("Dein Konto bei {server} / Your account at {server}"),
            [
                &format!(
                    "Mit dieser Adresse wurde ein Konto bei {server} angefragt. Du hast schon eines und meldest dich hier an:"
                ),
                "Dort kannst du auch ein neues Passwort anfordern. Warst du das nicht, ist nichts zu tun.",
            ],
            [
                &format!("An account at {server} was asked for with this address. You have one already, and log in here:"),
                "You can ask for a new password there. If that was not you, there is nothing to do.",
            ],
            link,
        )
        .await
    }

    /// The link that sets a new password.
    pub async fn reset_password(&self, to: &str, server: &str, link: &str) -> Result<(), String> {
        self.with_link(
            to,
            &format!("Neues Passwort für {server} / New password for {server}"),
            [
                &format!("Mit diesem Link setzt du ein neues Passwort für dein Konto bei {server}:"),
                "Der Link gilt 24 Stunden. Warst du das nicht, ist nichts zu tun: Dein Passwort bleibt, wie es ist.",
            ],
            [
                &format!("This link sets a new password for your account at {server}:"),
                "The link is valid for 24 hours. If that was not you, there is nothing to do: your password stays as it is.",
            ],
            link,
        )
        .await
    }

    /// A message of one link, in German and in English, with a line before it
    /// and one after.
    async fn with_link(
        &self,
        to: &str,
        subject: &str,
        german: [&str; 2],
        english: [&str; 2],
        link: &str,
    ) -> Result<(), String> {
        let [text, html] = [
            [german, english]
                .map(|[before, after]| format!("{before}\n\n{link}\n\n{after}\n"))
                .join("\n---\n\n"),
            [german, english]
                .map(|[before, after]| {
                    format!(
                        "<p>{}</p><p><a href=\"{link}\">{link}</a></p><p style=\"color:#666\">{}</p>",
                        escape(before),
                        escape(after),
                        link = escape(link),
                    )
                })
                .join("<hr>"),
        ];
        self.send(to, subject.to_string(), text, html)
            .await
            .map(|_| ())
    }

    /// Sends an invitation. `Ok(false)` where there is nothing to send with.
    pub async fn invite(
        &self,
        to: &str,
        organisation: &str,
        inviter: &str,
        link: &str,
    ) -> Result<bool, String> {
        let subject = format!("Einladung zu {organisation} / Invitation to {organisation}");
        let text = format!(
            "{inviter} lädt dich zu {organisation} in Cantara ein.\n\
             Mit diesem Link legst du ein Konto an oder meldest dich an:\n\n{link}\n\n\
             Der Link gilt 14 Tage.\n\n---\n\n\
             {inviter} invites you to {organisation} on Cantara.\n\
             This link creates an account or logs you in:\n\n{link}\n\n\
             The link is valid for 14 days.\n"
        );
        let html = format!(
            "<p>{inviter} lädt dich zu <strong>{organisation}</strong> in Cantara ein.</p>\
             <p><a href=\"{link}\">Einladung annehmen</a></p>\
             <p style=\"color:#666\">Der Link gilt 14 Tage.</p><hr>\
             <p>{inviter} invites you to <strong>{organisation}</strong> on Cantara.</p>\
             <p><a href=\"{link}\">Accept the invitation</a></p>\
             <p style=\"color:#666\">The link is valid for 14 days.</p>",
            inviter = escape(inviter),
            organisation = escape(organisation),
            link = escape(link),
        );
        self.send(to, subject, text, html).await
    }

    async fn send(
        &self,
        to: &str,
        subject: String,
        text: String,
        html: String,
    ) -> Result<bool, String> {
        let from = match self {
            Mailer::Off => return Ok(false),
            Mailer::Smtp { from, .. } | Mailer::Directory { from, .. } => from.clone(),
        };
        let to: Mailbox = to.parse().map_err(|error| format!("{to}: {error}"))?;
        let message = Message::builder()
            .from(from)
            .to(to)
            .subject(subject)
            .multipart(
                MultiPart::alternative()
                    .singlepart(
                        SinglePart::builder()
                            .header(ContentType::TEXT_PLAIN)
                            .body(text),
                    )
                    .singlepart(
                        SinglePart::builder()
                            .header(ContentType::TEXT_HTML)
                            .body(html),
                    ),
            )
            .map_err(|error| error.to_string())?;

        match self {
            Mailer::Off => Ok(false),
            Mailer::Smtp { transport, .. } => transport
                .send(message)
                .await
                .map(|_| true)
                .map_err(|error| error.to_string()),
            Mailer::Directory { path, .. } => {
                let file = path.join(format!("{}.eml", uuid::Uuid::now_v7()));
                tokio::fs::write(&file, message.formatted())
                    .await
                    .map(|()| true)
                    .map_err(|error| error.to_string())
            }
        }
    }
}
