import { useApp } from '../api/client';
import type { Contract, Entitlement, License, Payment, Subscription } from '../api/engine';
import { useGet } from '../api/hooks';
import { Card } from '../ds';
import { Loaded } from '../ds/forms';
import { ContractTable } from './Contracts';
import { EntitlementTable, LicenseTable } from './Licenses';
import { PaymentList } from './Payments';
import { SubscriptionTable } from './Subscriptions';

/** What a customer holds, limited to what this user may read. */
export function CustomerRecords({ customerId }: { customerId: string }) {
  const { can } = useApp();
  return (
    <>
      {can('subscriptions.read') && (
        <Records<Subscription> title="Abbonamenti" path={`/subscriptions?customer_id=${customerId}`} table={(rows) => <SubscriptionTable rows={rows} />} />
      )}
      {can('licenses.read') && (
        <>
          <Records<License> title="Licenze" path={`/licenses?customer_id=${customerId}`} table={(rows) => <LicenseTable rows={rows} />} />
          <Records<Entitlement> title="Diritti di utilizzo" path={`/entitlements?customer_id=${customerId}`} table={(rows) => <EntitlementTable rows={rows} showCustomer={false} />} />
        </>
      )}
      {can('payments.read') && (
        <Records<Payment> title="Pagamenti" path={`/payments?customer_id=${customerId}`} table={(rows) => <PaymentList rows={rows} />} />
      )}
      {can('contracts.read') && (
        <Records<Contract> title="Contratti" path={`/contracts?customer_id=${customerId}`} table={(rows) => <ContractTable rows={rows} />} />
      )}
    </>
  );
}

function Records<T>({ title, path, table }: { title: string; path: string; table: (rows: T[]) => React.ReactNode }) {
  const query = useGet<T[]>(path);
  return (
    <Card title={title}>
      <Loaded query={query}>{table}</Loaded>
    </Card>
  );
}
