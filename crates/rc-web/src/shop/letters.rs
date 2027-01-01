//! Letters about orders: in the language of the customer, in the theme of the store.

use super::dress::Wardrobe;
use super::head::Site;
use rc_app::mail::{self, Mail};
use rc_app::order::{self, LETTER, LETTER_ATTEMPTS, Letter, LetterSent, OrderShown, SplitLetter};
use rc_app::storefront::{self, CHECKOUT, Visit};
use rc_app::worker::{Job, JobError, Lease, Worker};
use rc_app::{App, AppError, Result};
use rc_infra::{MailTrouble, mail as smtp};
use rc_theme::{LetterText, OfStore, Themes};
use serde::{Deserialize, Serialize};
use url::Url;
use uuid::Uuid;

/// What writes letters. It works without a server too: in a process of its own.
#[derive(Clone)]
pub struct Post {
    pub themes: Themes,
    pub public_url: Url,
}
#[derive(Deserialize)]
struct Task {
    order: Uuid,
    letter: Letter,
    #[serde(default)]
    event: Option<Uuid>,
    /// One of those who are told about new orders.
    #[serde(default)]
    to: Option<String>,
}
/// What a template gets. Names here are a contract with themes.
#[derive(Serialize)]
struct Model<'a> {
    locale: &'a str,
    direction: &'static str,
    store: Store<'a>,
    /// Goes before `/files/…`: a letter is read far from the shop.
    origin: &'a str,
    ambiguous_currencies: bool,
    /// `null` in a letter that only checks whether letters come.
    order: Option<&'a OrderShown>,
    /// The page of the order. For the owner: in the admin panel.
    url: String,
    /// What the letter is about: a note, a parcel, a reason.
    step: Option<&'a order::StepShown>,
    shipment: Option<&'a order::ShipmentShown>,
}
#[derive(Serialize)]
struct Store<'a> {
    name: &'a str,
    url: String,
}

fn file(letter: Letter) -> &'static str {
    match letter {
        Letter::Placed => "placed",
        Letter::Shipped => "shipped",
        Letter::Cancelled => "cancelled",
        Letter::Note => "note",
        Letter::Paid => "paid",
        Letter::Refunded => "refunded",
        Letter::NewOrder => "new-order",
        Letter::Attention => "attention",
    }
}

impl Post {
    pub fn register(self, w: Worker) -> Worker {
        w.job(LETTER, move |app, job, lease| {
            let post = self.clone();
            Box::pin(async move { post.deliver(app, job, lease).await })
        })
    }
    async fn deliver(&self, app: &App, job: &Job, lease: &Lease) -> Result<(), JobError> {
        let task: Task = serde_json::from_value(job.payload.clone()).map_err(|e| JobError::Fatal(e.to_string()))?;
        let to_owner = task.letter.to_owner();
        let o = order::shown(app, task.order, None).await?;
        let sent = |to: Option<String>, trouble: Option<String>| LetterSent { order: task.order, letter: task.letter, to, trouble };
        let Some(mail) = mail::load(app, Some(o.store)).await? else {
            // Whoever opens the order sees that the customer knows nothing.
            if !to_owner {
                order::letter_sent(app, lease, sent(None, None)).await?;
            }
            return Ok(());
        };
        let to = match (&task.to, to_owner) {
            (Some(one), _) => one.clone(),
            (None, false) => o.email.clone(),
            (None, true) => match &mail.notify[..] {
                [] => return Ok(()),
                [one] => one.clone(),
                many => {
                    let each = SplitLetter { order: task.order, letter: task.letter, event: task.event, to: many.to_vec() };
                    return Ok(app.execute_leased(&rc_app::worker::who(lease), &each, lease).await?);
                }
            },
        };
        let (name, text) = self.write(app, &o, task.letter, task.event).await?;
        let reply_to = if to_owner { Some(o.email.clone()) } else { mail.notify.first().cloned() };
        match send(&mail, job.id, name, reply_to, vec![to.clone()], text).await {
            Ok(()) => Ok(order::letter_sent(app, lease, sent(Some(to), None)).await?),
            // It will not come however many times it is sent, and the owner has to call this customer.
            Err(MailTrouble::Refused(e)) => Ok(order::letter_sent(app, lease, sent(Some(to), Some(e))).await?),
            Err(MailTrouble::Later(e)) => {
                if job.attempt >= LETTER_ATTEMPTS {
                    app.execute(&rc_app::worker::who(lease), &sent(Some(to), Some(e.clone()))).await?;
                }
                Err(JobError::Retry(e))
            }
        }
    }
    /// The name of the store and the letter.
    async fn write(&self, app: &App, o: &OrderShown, letter: Letter, event: Option<Uuid>) -> Result<(String, LetterText)> {
        let to_owner = letter.to_owner();
        let v = self.visit(app, o.store, (!to_owner).then_some(o.locale.as_str())).await?;
        let site = Site::new(&self.public_url, v.front.domain.as_deref());
        // Customers do not see everything that the owner is told.
        let happened = match event {
            Some(id) => Some(order::happened(app, id).await?),
            None => None,
        };
        let step = happened.as_ref().map(|h| o.steps.iter().find(|s| s.id == h.id).unwrap_or(h));
        let m = Model {
            order: Some(o),
            url: if to_owner {
                format!("{}admin/orders/{}", self.public_url, o.id)
            } else {
                site.full(&format!("{}/{}", v.link(CHECKOUT), order::link(app, o.id)))
            },
            step,
            // A parcel is written down a moment before its step, and the next parcel after it.
            shipment: step.and_then(|s| o.shipments.iter().rev().find(|p| p.id < s.id)),
            ..self.model(&v, &site)
        };
        Ok((v.front.name.clone(), self.render(&v, file(letter), &m)?))
    }
    /// To see whether letters come at all. `common`: with what is common for all stores, even if this one has its own.
    pub async fn test(&self, app: &App, store: Uuid, common: bool, to: &str) -> Result<Result<(), String>> {
        let Some(mail) = mail::load(app, (!common).then_some(store)).await? else {
            return Err(AppError::conflict("no_mail", "write the server and the address first"));
        };
        let v = self.visit(app, store, None).await?;
        let site = Site::new(&self.public_url, v.front.domain.as_deref());
        let text = self.render(&v, "test", &self.model(&v, &site))?;
        let sent = send(&mail, Uuid::now_v7(), v.front.name.clone(), None, vec![to.to_string()], text).await;
        Ok(sent.map_err(|e| e.to_string()))
    }

    async fn visit(&self, app: &App, store: Uuid, locale: Option<&str>) -> Result<Visit> {
        let front = storefront::front_of(app, store).await?.ok_or(AppError::NotFound("store"))?;
        let main = front.languages.first().map(|l| l.locale.clone()).unwrap_or_default();
        Visit::new(app, front, locale.unwrap_or(&main), None)
    }
    fn model<'a>(&self, v: &'a Visit, site: &'a Site) -> Model<'a> {
        Model {
            locale: &v.locale,
            direction: rc_theme::direction(&v.locale),
            store: Store { name: &v.front.name, url: site.full(&v.link("")) },
            origin: &site.origin,
            ambiguous_currencies: rc_theme::same_sign(v.front.currencies.iter().map(|c| c.code.as_str())),
            order: None,
            url: String::new(),
            step: None,
            shipment: None,
        }
    }
    /// A letter that the theme cannot write is written by the standard one: the customer waits for it.
    fn render(&self, v: &Visit, name: &str, m: &Model) -> Result<LetterText> {
        let code = &v.front.theme;
        let (theme, _) = self.themes.get(code, &v.front.theme_edits, false);
        let words = Wardrobe::default().words(v, "");
        let of_store =
            OfStore { words: words.clone(), settings: v.front.look.tuned(code).cloned().unwrap_or_default(), settings_url: None };
        let text = theme.letter(name, m, &of_store).or_else(|e| {
            tracing::error!(theme = code, letter = name, error = %e, "the letter is written by the standard theme");
            self.themes.failed(code, name, &e);
            self.themes.standard().letter(name, m, &OfStore { words, ..Default::default() })
        });
        text.map_err(AppError::internal)
    }
}
async fn send(
    mail: &Mail,
    id: Uuid,
    store: String,
    reply_to: Option<String>,
    to: Vec<String>,
    text: LetterText,
) -> Result<(), MailTrouble> {
    let LetterText { subject, html, text } = text;
    let letter = smtp::Letter { id: id.simple().to_string(), from: (store, mail.from.clone()), reply_to, to, subject, html, text };
    smtp::send(&mail.server, letter).await
}
