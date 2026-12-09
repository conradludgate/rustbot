use std::borrow::Cow;
use tracing::Instrument as _;

use anyhow::Error;
use tracing::warn;

use crate::types::Context;

use super::{
	api::{
		AliasingModel, ClippyRequest, CommandFlags, CrateType, MacroExpansionRequest, MiriRequest,
		PlayResult, apply_online_rustfmt,
	},
	util::{
		GenericHelp, ResultHandling, extract_relevant_lines, generic_help, maybe_wrapped,
		parse_flags, send_reply, strip_fn_main_boilerplate_from_formatted, stub_message,
	},
};

/// Run code and detect undefined behavior using Miri
#[poise::command(
	prefix_command,
	track_edits,
	help_text_fn = "miri_help",
	category = "Playground"
)]
#[tracing::instrument(
	name = "command.miri",
	skip_all,
	fields(
		command = %ctx.command().qualified_name,
		author.id = ctx.author().id.get(),
		channel.id = ctx.channel_id().get(),
		guild.id = ctx.guild_id().map(poise::serenity_prelude::GuildId::get),
	),
	err(Debug),
)]
pub async fn miri(
	ctx: Context<'_>,
	args: poise::KeyValueArgs,
	code: poise::CodeBlock,
) -> Result<(), Error> {
	ctx.say(stub_message(ctx))
		.instrument(crate::helpers::discord_operation_span("reply.send"))
		.await?;
	let code = &maybe_wrapped(
		&code.code,
		ResultHandling::Discard,
		ctx.prefix().contains("Sweat"),
	);
	let mut flags = CommandFlags::default();
	let mut flag_parse_errors = String::new();
	let mut aliasing_model = AliasingModel::default();

	parse_flags! { args, flag_parse_errors, [
		("edition", flags.edition),
		("aliasingModel", aliasing_model),
	] }

	let mut result: PlayResult = ctx
		.data()
		.http
		.post(ctx.data().external_apis.playground_url("miri"))
		.json(&MiriRequest {
			code,
			edition: flags.edition,
			aliasing_model,
		})
		.with_extension(crate::telemetry::ExternalOperation::new(
			"rust-playground.miri",
			"rust-playground",
		))
		.send()
		.await?
		.json()
		.await?;

	result.stderr = extract_relevant_lines(
		&result.stderr,
		&["Running `/playground"],
		&["error: aborting"],
	)
	.to_owned();

	send_reply(ctx, result, code, &flags, &flag_parse_errors).await
}

#[must_use]
pub fn miri_help() -> String {
	generic_help(GenericHelp {
		command: "miri",
		desc: "Execute this program in the Miri interpreter to detect certain cases of undefined \
        behavior (like out-of-bounds memory access)",
		mode_and_channel: false,
		// Playgrounds sends miri warnings/errors and output in the same field so we can't filter
		// warnings out
		warn: false,
		aliasing_model: true,
		run: false,
		example_code: "code",
	})
}

/// Expand macros to their raw desugared form
#[poise::command(
	prefix_command,
	track_edits,
	help_text_fn = "expand_help",
	category = "Playground"
)]
#[tracing::instrument(
	name = "command.expand",
	skip_all,
	fields(
		command = %ctx.command().qualified_name,
		author.id = ctx.author().id.get(),
		channel.id = ctx.channel_id().get(),
		guild.id = ctx.guild_id().map(poise::serenity_prelude::GuildId::get),
	),
	err(Debug),
)]
pub async fn expand(
	ctx: Context<'_>,
	args: poise::KeyValueArgs,
	code: poise::CodeBlock,
) -> Result<(), Error> {
	ctx.say(stub_message(ctx))
		.instrument(crate::helpers::discord_operation_span("reply.send"))
		.await?;

	let code = maybe_wrapped(&code.code, ResultHandling::None, false);
	let was_fn_main_wrapped = matches!(code, Cow::Owned(_));

	let mut flags = CommandFlags::default();
	let mut flag_parse_errors = String::new();
	parse_flags! { args, flag_parse_errors, [
		("edition", flags.edition),
	] }

	let mut result: PlayResult = ctx
		.data()
		.http
		.post(ctx.data().external_apis.playground_url("macro-expansion"))
		.json(&MacroExpansionRequest {
			code: &code,
			edition: flags.edition,
		})
		.with_extension(crate::telemetry::ExternalOperation::new(
			"rust-playground.expand",
			"rust-playground",
		))
		.send()
		.await?
		.json()
		.await?;

	result.stderr = extract_relevant_lines(
		&result.stderr,
		&["Finished ", "Compiling playground"],
		&["error: aborting"],
	)
	.to_owned();

	if result.success {
		match apply_online_rustfmt(ctx, &result.stdout, flags.edition).await {
			Ok(PlayResult {
				success: true,
				stdout,
				..
			}) => result.stdout = stdout,
			Ok(PlayResult {
				success: false,
				stderr,
				..
			}) => warn!(
				"Huh, rustfmt failed even though this code successfully passed through macro expansion before: {}",
				stderr
			),
			Err(e) => warn!("Couldn't run rustfmt: {}", e),
		}
	}
	if was_fn_main_wrapped {
		result.stdout = strip_fn_main_boilerplate_from_formatted(&result.stdout);
	}

	send_reply(ctx, result, &code, &flags, &flag_parse_errors).await
}

#[must_use]
pub fn expand_help() -> String {
	generic_help(GenericHelp {
		command: "expand",
		desc: "Expand macros to their raw desugared form",
		mode_and_channel: false,
		warn: false,
		run: false,
		aliasing_model: false,
		example_code: "code",
	})
}

/// Catch common mistakes using the Clippy linter
#[poise::command(
	prefix_command,
	track_edits,
	help_text_fn = "clippy_help",
	category = "Playground"
)]
#[tracing::instrument(
	name = "command.clippy",
	skip_all,
	fields(
		command = %ctx.command().qualified_name,
		author.id = ctx.author().id.get(),
		channel.id = ctx.channel_id().get(),
		guild.id = ctx.guild_id().map(poise::serenity_prelude::GuildId::get),
	),
	err(Debug),
)]
pub async fn clippy(
	ctx: Context<'_>,
	args: poise::KeyValueArgs,
	code: poise::CodeBlock,
) -> Result<(), Error> {
	ctx.say(stub_message(ctx))
		.instrument(crate::helpers::discord_operation_span("reply.send"))
		.await?;

	let code = &format!(
		// dead_code: https://github.com/kangalioo/rustbot/issues/44
		// let_unit_value: silence warning about `let _ = { ... }` wrapper that swallows return val
		"#![allow(dead_code, clippy::let_unit_value)]\n{}",
		maybe_wrapped(
			&code.code,
			ResultHandling::Discard,
			ctx.prefix().contains("Sweat"),
		)
	);

	let mut flags = CommandFlags::default();
	let mut flag_parse_errors = String::new();
	parse_flags! { args, flag_parse_errors, [
		("edition", flags.edition),
	]}

	let mut result: PlayResult = ctx
		.data()
		.http
		.post(ctx.data().external_apis.playground_url("clippy"))
		.json(&ClippyRequest {
			code,
			edition: flags.edition,
			crate_type: CrateType::Binary,
		})
		.with_extension(crate::telemetry::ExternalOperation::new(
			"rust-playground.clippy",
			"rust-playground",
		))
		.send()
		.await?
		.json()
		.await?;

	result.stderr = extract_relevant_lines(
		&result.stderr,
		&["Checking playground", "Running `/playground"],
		&[
			"error: aborting",
			"1 warning emitted",
			"warnings emitted",
			"Finished ",
		],
	)
	.to_owned();

	send_reply(ctx, result, code, &flags, &flag_parse_errors).await
}

#[must_use]
pub fn clippy_help() -> String {
	generic_help(GenericHelp {
		command: "clippy",
		desc: "Catch common mistakes and improve the code using the Clippy linter",
		mode_and_channel: false,
		warn: false,
		run: false,
		aliasing_model: false,
		example_code: "code",
	})
}

/// Format code using rustfmt
#[poise::command(
	prefix_command,
	track_edits,
	help_text_fn = "fmt_help",
	category = "Playground"
)]
#[tracing::instrument(
	name = "command.fmt",
	skip_all,
	fields(
		command = %ctx.command().qualified_name,
		author.id = ctx.author().id.get(),
		channel.id = ctx.channel_id().get(),
		guild.id = ctx.guild_id().map(poise::serenity_prelude::GuildId::get),
	),
	err(Debug),
)]
pub async fn fmt(
	ctx: Context<'_>,
	args: poise::KeyValueArgs,
	code: poise::CodeBlock,
) -> Result<(), Error> {
	ctx.say(stub_message(ctx))
		.instrument(crate::helpers::discord_operation_span("reply.send"))
		.await?;

	let code = &maybe_wrapped(&code.code, ResultHandling::None, false);
	let was_fn_main_wrapped = matches!(code, Cow::Owned(_));

	let mut flags = CommandFlags::default();
	let mut flag_parse_errors = String::new();
	parse_flags! { args, flag_parse_errors, [
		("edition", flags.edition),
	]}

	let mut result = apply_online_rustfmt(ctx, code, flags.edition).await?;

	if was_fn_main_wrapped {
		result.stdout = strip_fn_main_boilerplate_from_formatted(&result.stdout);
	}

	send_reply(ctx, result, code, &flags, &flag_parse_errors).await
}

#[must_use]
pub fn fmt_help() -> String {
	generic_help(GenericHelp {
		command: "fmt",
		desc: "Format code using rustfmt",
		mode_and_channel: false,
		warn: false,
		aliasing_model: false,
		run: false,
		example_code: "code",
	})
}
