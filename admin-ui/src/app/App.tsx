import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Activity, useEffect, useState } from "react";
import type { Profile } from "../api/client.gen";
import { onSessionLost } from "../api/http";
import { meQuery } from "../api/queries";
import { useI18n } from "../i18n";
import { setAskToLeave, useLocation } from "../lib/router";
import { AuthLayout } from "../pages/auth/AuthLayout";
import { CodePage } from "../pages/auth/CodePage";
import { LinkPage } from "../pages/auth/LinkPage";
import { SignInPage } from "../pages/auth/SignInPage";
import { AskHost, ask } from "../ui/Dialog";
import { Loaded } from "../ui/Page";
import { Toasts } from "../ui/Toasts";
import { MeContext } from "./access";
import { Remedies } from "./Remedies";
import { Shell } from "./Shell";

const nobody: Profile = { state: "anonymous", mfa: false, permissions: [], everywhere: [], by_store: {} };

export function App() {
  const { t } = useI18n();
  const { path } = useLocation();
  useEffect(() => {
    const { unsavedTitle: title, unsavedText: text, leave: action, stay: cancel } = t.common;
    setAskToLeave(() => ask({ title, text, action, cancel, danger: true }));
  }, [t]);
  return (
    <>
      <Gate atLink={path === "/link"} />
      <AskHost />
      <Toasts />
    </>
  );
}

/** Decides who is in front of us and what they should see. There is no sign-in address: the page asked for just waits. */
function Gate({ atLink }: { atLink: boolean }) {
  const queries = useQueryClient();
  const me = useQuery(meQuery);
  /** The last person signed in here. Stays after the session has ended. */
  const [person, setPerson] = useState<Profile | null>(null);
  const state = me.data?.state;
  if (me.data && state === "signed_in" && me.data !== person) setPerson(me.data);
  useEffect(() => onSessionLost(() => queries.setQueryData(meQuery.queryKey, nobody)), [queries]);

  /** After signing in. What the previous person has read must not be shown to another one. */
  async function entered() {
    const next = await queries.fetchQuery({ ...meQuery, staleTime: 0 });
    if (next.state === "signed_in" && next.id !== person?.id) queries.removeQueries({ predicate: (q) => q.queryKey[0] !== "me" });
  }
  function signedOut() {
    setPerson(null);
    queries.clear();
    queries.setQueryData(meQuery.queryKey, nobody);
  }

  if (atLink) return <LinkPage me={me.data} onDone={entered} />;
  if (!me.data) {
    return (
      <AuthLayout>
        <Loaded query={me}>{() => null}</Loaded>
      </AuthLayout>
    );
  }
  return (
    <>
      {state === "anonymous" && <SignInPage onDone={entered} sessionEnded={person !== null} />}
      {state === "needs_code" && <CodePage onDone={entered} onOther={signedOut} />}
      {person && (
        // When the session ends in the middle of the work, the page stays underneath with everything that was typed,
        // and is shown again as soon as the same person is back.
        <Activity mode={state === "signed_in" ? "visible" : "hidden"}>
          <MeContext value={person}>
            <Shell key={person.id} onSignedOut={signedOut} />
            <Remedies />
          </MeContext>
        </Activity>
      )}
    </>
  );
}
