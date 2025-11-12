use anyhow::{Context, Result, anyhow};
use std::sync::OnceLock;
use wstd::http::{Body, Request, Response};

#[wstd::http_server]
async fn main(req: Request<Body>) -> Result<Response<Body>> {
    match handle(req).await {
        Ok(body) => Ok(Response::builder()
            .status(200)
            .header("Content-Type", "application/json")
            .body(body.into())
            .unwrap()),
        Err(e) => Ok(Response::builder()
            .status(500)
            .body(format!("{e:?}").into())
            .unwrap()),
    }
}

async fn handle(mut req: Request<Body>) -> Result<String> {
    let filter = get_filter();
    let inputs = jaq_core::RcIter::new(core::iter::empty());

    let body = req.body_mut().contents().await?;
    let mut lexer = hifijson::SliceLexer::new(&body);
    let body_val = hifijson::token::Lex::exactly_one(&mut lexer, jaq_json::Val::parse)
        .context("parsing body json")?;

    let vals = filter
        .run((jaq_core::Ctx::new([], &inputs), body_val))
        .collect::<Result<Vec<jaq_json::Val>, jaq_json::Error>>()
        .map_err(|es| anyhow!("filter errors {es:?}"))?;
    let val = vals
        .first()
        .ok_or_else(|| anyhow::anyhow!("one result from filter"))?;
    Ok(format!("{val}"))
}

type Filt = jaq_core::Filter<jaq_core::Native<jaq_json::Val>>;
pub fn get_filter() -> &'static Filt {
    fn create_filter() -> Result<Filt> {
        use jaq_core::load::{Arena, File, Loader};
        let file = File {
            code: option_env!("JAQ_PROGRAM").unwrap_or(".[]"),
            path: (),
        };
        let arena = Arena::default();
        let loader = Loader::new(jaq_std::defs().chain(jaq_json::defs()));
        let modules = loader
            .load(&arena, file)
            .map_err(|es| anyhow!("loader errors {es:?}"))?;
        let filter = jaq_core::Compiler::default()
            .with_funs(jaq_std::funs().chain(jaq_json::funs()))
            .compile(modules)
            .map_err(|es| anyhow!("compiler errors {es:?}"))?;
        Ok(filter)
    }

    static FILTER: OnceLock<Filt> = OnceLock::new();
    FILTER.get_or_init(|| create_filter().unwrap())
}

#[component_init::init]
fn init() {
    let _ = get_filter();
}
