import { useQuery } from "@tanstack/react-query";
import { KeyRound } from "lucide-react";
import { permissionsQuery } from "../../api/queries";
import { useCan, useMe } from "../../app/access";
import { sections } from "../../app/sections";
import { useI18n } from "../../i18n";
import { Link } from "../../lib/router";
import { LinkButton } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { Card, Empty, PageHeader } from "../../ui/Page";
import css from "./HomePage.module.css";

export default function HomePage() {
  const { t } = useI18n();
  const me = useMe();
  const can = useCan();
  const mine = sections.filter((s) => can(s.needs));
  const permissions = useQuery({ ...permissionsQuery, enabled: !me.mfa });
  const needsMfa = !me.mfa && permissions.data?.some((p) => p.strong && can(p.key));
  if (!mine.length) {
    return (
      <>
        <PageHeader title={t.shell.homeTitle(me.name ?? "")} />
        <Card>
          <Empty icon={KeyRound} title={t.shell.homeEmptyTitle}>
            {t.shell.homeEmptyText}
          </Empty>
        </Card>
      </>
    );
  }
  return (
    <>
      <PageHeader title={t.shell.homeTitle(me.name ?? "")} intro={t.shell.homeText} />
      <div className="stack">
        {needsMfa && (
          <Callout tone="warn" title={t.shell.mfaOffTitle}>
            <p>{t.shell.mfaOffText}</p>
            <div>
              <LinkButton to="/profile">{t.shell.mfaOffAction}</LinkButton>
            </div>
          </Callout>
        )}
        <ul className={css.grid}>
          {mine.map(({ id, path, icon: Icon }) => (
            <li key={id}>
              <Link to={path}>
                <Icon size={22} strokeWidth={1.75} aria-hidden="true" />
                <h2>{t.shell.sections[id]}</h2>
                <p>{t.shell.about[id]}</p>
              </Link>
            </li>
          ))}
        </ul>
      </div>
    </>
  );
}
