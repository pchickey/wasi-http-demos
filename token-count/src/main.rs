use anyhow::{Context, Error, Result, format_err};
use serde_json::json;
use wstd::http::{Body, Client, Request, Response, StatusCode};

async fn handle(mut request: Request<Body>) -> Result<Response<Body>> {
    let bpe = tiktoken_rs::p50k_base().context("p50k_base")?;
    let prompt = request
        .body_mut()
        .str_contents()
        .await
        .context("gathering body")?;
    let prompt_tokens = bpe.encode_with_special_tokens(prompt);

    let llama_body = json!({
        "model": "gemma3:1b",
        "stream": false,
        "prompt": prompt,
    });

    let llama_req = Request::post("http://127.0.0.1:11434/api/generate")
        .header("X-prompt-token-count", format!("{}", prompt_tokens.len()))
        .body(serde_json::to_string(&llama_body).context("encoding json")?)
        .unwrap();

    let mut llama_resp = Client::new()
        .send(llama_req)
        .await
        .context("upstream to llama")?;

    if llama_resp.status() != 200 {
        return Err(format_err!(
            "llama error\n{}: {}\nfor request:\n{}",
            llama_resp.status(),
            llama_resp
                .body_mut()
                .str_contents()
                .await
                .context("upstream body")?,
            serde_json::to_string(&llama_body).unwrap(),
        ))
        .context(StatusCode::BAD_GATEWAY);
    }
    let llama_body: serde_json::Value = llama_resp
        .body_mut()
        .json()
        .await
        .context("upstream body")?;

    let llama_prompt_eval_count = llama_body
        .get("prompt_eval_count")
        .ok_or(Error::msg("body json should have prompt_eval_count"))?
        .as_u64()
        .ok_or(Error::msg("prompt_eval_count should be u64"))?;
    let llama_eval_count = llama_body
        .get("eval_count")
        .ok_or(Error::msg("body json should have eval_count"))?
        .as_u64()
        .ok_or(Error::msg("eval_count should be u64"))?;

    let llama_response = llama_body
        .get("response")
        .ok_or(Error::msg("body json should have response"))?
        .as_str()
        .ok_or(Error::msg(
            "response field of llama response json should be string",
        ))?;

    let response_tokens = bpe.encode_with_special_tokens(llama_response);

    let resp = Response::builder()
        .status(200)
        .header("X-prompt-token-count", format!("{}", prompt_tokens.len()))
        .header(
            "X-response-token-count",
            format!("{}", response_tokens.len()),
        )
        .header(
            "X-prompt-eval-count",
            format!("{}", llama_prompt_eval_count),
        )
        .header("X-eval-count", format!("{}", llama_eval_count))
        .body(serde_json::to_string(&llama_body).unwrap().into())
        .unwrap();

    Ok(resp)
}

/// The wstd http server runs `handle` and then packages the success or error into
/// the appropriate http response.
#[wstd::http_server]
async fn main(req: Request<Body>) -> Result<Response<Body>> {
    match handle(req).await {
        Ok(resp) => Ok(resp),
        Err(e) => Ok(Response::builder()
            .status(
                // If handle's Error contains a StatusCode in the context, we
                // use it here, or default to 503 internal server error.
                e.downcast_ref::<StatusCode>()
                    .unwrap_or(&StatusCode::INTERNAL_SERVER_ERROR),
            )
            // Since this is a demo, use the debug representation for the
            // error body. In prod you'd perhaps log this.
            .body(format!("{e:?}").into())
            .unwrap()),
    }
}
