import { useQuery } from "@tanstack/react-query";
import * as api from "../../api/client.gen";
import { ApiError } from "../../api/http";
import { useI18n } from "../../i18n";
import { useForm } from "../../lib/form";
import { navigate } from "../../lib/router";
import { LinkButton } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { PasswordField, TextField } from "../../ui/Field";
import { Form, Loaded, PageHeader } from "../../ui/Page";
import { AuthLayout } from "./AuthLayout";
import { forgetToken, useToken } from "./token";

interface Props {
  me?: api.Profile;
  onDone: () => Promise<void>;
}

/** One-time links: creating the owner, accepting an invitation, setting a new password. */
export function LinkPage(p: Props) {
  const token = useToken();
  return <AuthLayout>{token ? <ByToken key={token} token={token} {...p} /> : <DeadEnd kind="Empty" />}</AuthLayout>;
}

function DeadEnd({ kind }: { kind: "Empty" | "Bad" }) {
  const { t } = useI18n();
  return (
    <>
      <PageHeader title={t.auth[`link${kind}Title`]} intro={t.auth[`link${kind}Text`]} />
      <div>
        <LinkButton to="/">{t.auth.toSignIn}</LinkButton>
      </div>
    </>
  );
}

function ByToken({ token, me, onDone }: Props & { token: string }) {
  // The token is not in the key: keys of queries are visible in developer tools and error reports.
  const info = useQuery({
    queryKey: ["link"],
    queryFn: ({ signal }) => api.linkInfo({ body: { token } }, signal),
    gcTime: 0,
    staleTime: Infinity,
  });
  if (info.error instanceof ApiError && info.error.code === "not_found") return <DeadEnd kind="Bad" />;
  return <Loaded query={info}>{(i) => <SetPassword info={i} token={token} me={me} onDone={onDone} />}</Loaded>;
}

function SetPassword({ info, token, me, onDone }: Props & { info: api.LinkInfo; token: string }) {
  const { t } = useI18n();
  const isOwner = info.kind === "setup";
  const form = useForm({
    initial: { name: "", email: "", password: "" },
    required: isOwner ? ["name", "email", "password"] : ["password"],
    guard: false,
    // biome-ignore lint/correctness/useHookAtTopLevel: a request, the server calls it `use_link`
    submit: ({ name, email, password }) => api.useLink({ body: { token, password, ...(isOwner && { name, email }) } }),
    async done() {
      await onDone();
      await navigate("/", { replace: true });
      forgetToken();
    },
  });
  // Someone may have used the link in another tab in the meantime.
  if (form.problem instanceof ApiError && form.problem.code === "not_found") return <DeadEnd kind="Bad" />;

  const text = {
    setup: { title: t.auth.setupTitle, intro: t.auth.setupText, action: t.auth.setupAction },
    invite: { title: t.auth.inviteTitle, intro: t.auth.inviteText(info.name ?? ""), action: t.auth.inviteAction },
  }[info.kind] ?? { title: t.auth.resetTitle, intro: t.auth.resetText, action: t.auth.resetAction };
  return (
    <>
      <PageHeader title={text.title} intro={text.intro} />
      {me?.state === "signed_in" && <Callout tone="warn">{t.auth.asOther(me.email ?? "")}</Callout>}
      <Form form={form} action={text.action} always>
        {isOwner ? (
          <>
            <TextField label={t.auth.name} autoComplete="name" {...form.field("name")} />
            <TextField type="email" label={t.auth.email} autoComplete="username" spellCheck={false} {...form.field("email")} />
          </>
        ) : (
          // Tells password managers whose password this is.
          <TextField
            type="email"
            label={t.auth.email}
            autoComplete="username"
            value={info.email ?? ""}
            onChange={() => {}}
            disabled
          />
        )}
        <PasswordField
          label={t.auth.newPassword}
          hint={t.auth.passwordHint}
          autoComplete="new-password"
          {...form.field("password")}
        />
      </Form>
    </>
  );
}
