import {
  BarChart3, Boxes, ClipboardList, CreditCard, FileSignature, KeyRound, LayoutDashboard,
  type LucideIcon, Plug, Repeat, Settings, Tags, Users,
} from 'lucide-react';

export interface Destination {
  label: string;
  icon: LucideIcon;
  to: string;
  permission?: string;
}

/** Grouped by what the person is doing, not by how the system is built. */
export const sections: { title?: string; items: Destination[] }[] = [
  { items: [{ label: 'Dashboard', icon: LayoutDashboard, to: '/dashboard', permission: 'reports.read' }] },
  {
    title: 'Vendite',
    items: [
      { label: 'Ordini', icon: ClipboardList, to: '/orders', permission: 'orders.read' },
      { label: 'Pagamenti', icon: CreditCard, to: '/payments', permission: 'payments.read' },
      { label: 'Abbonamenti', icon: Repeat, to: '/subscriptions', permission: 'subscriptions.read' },
      { label: 'Contratti', icon: FileSignature, to: '/contracts', permission: 'contracts.read' },
      { label: 'Clienti', icon: Users, to: '/customers', permission: 'customers.read' },
    ],
  },
  {
    title: 'Offerta',
    items: [
      { label: 'Catalogo', icon: Boxes, to: '/catalog', permission: 'catalog.read' },
      { label: 'Prezzi e piani', icon: Tags, to: '/pricing', permission: 'pricing.read' },
      { label: 'Licenze', icon: KeyRound, to: '/licenses', permission: 'licenses.read' },
    ],
  },
  {
    title: 'Gestione',
    items: [
      { label: 'Report', icon: BarChart3, to: '/reports', permission: 'reports.read' },
      { label: 'Integrazioni', icon: Plug, to: '/integrations', permission: 'settings.read' },
      { label: 'Impostazioni', icon: Settings, to: '/settings' },
    ],
  },
];
