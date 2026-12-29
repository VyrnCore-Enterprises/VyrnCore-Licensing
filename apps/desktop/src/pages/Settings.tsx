import { useState } from 'react';
import { useApp } from '../api/client';
import { Alert, Button, PageHeader } from '../ds';
import { AuditLog } from './AuditLog';
import { Company } from './Company';
import { UsersPanel } from './Users';

export function SettingsPage() {
  const { can } = useApp();
  const tabs = [
    { label: 'Azienda', permission: 'settings.read', view: <Company /> },
    { label: 'Utenti e ruoli', permission: 'users.read', view: <UsersPanel /> },
    { label: 'Audit log', permission: 'audit.read', view: <AuditLog /> },
  ].filter((tab) => can(tab.permission));
  const [selected, setSelected] = useState(tabs[0]?.label);
  const current = tabs.find((tab) => tab.label === selected) ?? tabs[0];

  return (
    <>
      <PageHeader title="Impostazioni" />
      {!current ? (
        <Alert>Non hai il permesso di vedere le impostazioni.</Alert>
      ) : (
        <div className="max-w-5xl">
          <div role="tablist" className="mb-5 flex gap-2">
            {tabs.map((tab) => (
              <Button
                key={tab.label}
                role="tab"
                aria-selected={tab === current}
                variant={tab === current ? 'primary' : 'secondary'}
                onClick={() => setSelected(tab.label)}
              >
                {tab.label}
              </Button>
            ))}
          </div>
          {current.view}
        </div>
      )}
    </>
  );
}
