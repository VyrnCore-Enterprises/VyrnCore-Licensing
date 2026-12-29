import { useApp } from '../api/client';
import { SelectInput } from '../ds/forms';
import { type Theme, themes, useTheme } from '../shell/theme';
import { version } from '../../package.json';
import { Badge, Card, PageHeader } from '../ds';
import { UpdateStatus } from '../shell/Update';

export function Account() {
  const { me, session } = useApp();
  const [theme, setTheme] = useTheme(session);
  return (
    <>
      <PageHeader title="Il mio account" description="Identità e permessi verificati dal server." />
      <div className="grid max-w-3xl gap-4">
        <Card title="Profilo">
          <p className="font-medium">{me.display_name}</p>
          <p className="text-sm text-muted">{me.email}</p>
          <div className="mt-3 flex flex-wrap gap-2">
            {me.roles.map((role) => (
              <Badge key={role} tone="accent">{role}</Badge>
            ))}
          </div>
        </Card>
        <Card title="Aspetto">
          <div className="max-w-xs">
            <SelectInput label="Tema" value={theme} onChange={(v) => setTheme(v as Theme)} options={themes} />
          </div>
        </Card>
        <Card title="Permessi effettivi">
          <div className="flex flex-wrap gap-2">
            {me.permissions.map((permission) => (
              <Badge key={permission}>{permission}</Badge>
            ))}
          </div>
        </Card>
        <Card title="Informazioni">
          <p className="font-medium">VyrnCore Commerce {version}</p>
          <p className="text-sm text-muted">© VyrnCore S.r.l.s.</p>
          <UpdateStatus />
        </Card>
      </div>
    </>
  );
}
