import type { CashierUser } from "../types";

/**
 * Catálogo estándar de permisos del ERP sincronizados con el POS:
 * - 'pos:vender': Acceso a facturación y emisión de tickets
 * - 'pos:anular': Anular tickets o partidas
 * - 'caja:cuadre': Apertura y cierre de turnos de caja (Z-Report)
 * - 'inventario:ver': Consulta de productos y stock
 * - 'inventario:costos': Consulta de costos y márgenes comerciales
 * - 'inventario:ajustar': Movimientos manuales y ajustes de inventario
 * - 'pos:configuracion': Hardware, periféricos, medios de pago y desvinculación
 */
export type PosPermission =
  | "pos:operar"
  | "pos:vender"
  | "pos:cobrar"
  | "pos:anular"
  | "pos:anular_linea"
  | "pos:descuento"
  | "caja:abrir_turno"
  | "caja:cerrar_turno"
  | "caja:cuadre"
  | "caja:movimientos"
  | "caja:abrir_cajon"
  | "inventario:ver"
  | "inventario:costos"
  | "inventario:ajustar"
  | "clientes:ver"
  | "clientes:editar"
  | "clientes:credito"
  | "reportes:ver"
  | "pos:reportes"
  | "pos:configuracion"
  | "catalogo:categorias:gestionar"
  | "catalogo:etiquetas:gestionar"
  | "catalogo:categorias"
  | "catalogo:etiquetas"
  | string;

/**
 * Determina si el operador posee rango de Administrador (Superadmin o Admin de Empresa).
 */
export function isAdminUser(user: CashierUser | null): boolean {
  if (!user || !user.active) return false;
  const roleUpper = (user.role || "").toUpperCase();
  const erpRoleUpper = (user.erpRoleCode || "").toUpperCase();
  const profileUpper = (user.profileName || "").trim().toUpperCase();
  return (
    roleUpper === "SUPERADMINSAAS" ||
    roleUpper === "SUPERADMIN" ||
    roleUpper === "ADMIN" ||
    roleUpper === "ADMIN_EMPRESA" ||
    roleUpper === "ADMINISTRADOR" ||
    erpRoleUpper === "SUPERADMINSAAS" ||
    erpRoleUpper === "SUPERADMIN" ||
    erpRoleUpper === "ADMIN_EMPRESA" ||
    erpRoleUpper === "ADMIN" ||
    erpRoleUpper === "ADMINISTRADOR" ||
    profileUpper === "ADMINISTRADOR" ||
    profileUpper === "ADMIN"
  );
}

/**
 * Valida si un cajero/usuario cuenta con el permiso requerido.
 * Refleja exactamente la lógica Zero-Trust:
 * 1. SUPERADMINSAAS posee pase maestro irrestricto (*).
 * 2. Administradores (ADMIN / ADMIN_EMPRESA / perfil Administrador) siempre tienen acceso a la configuración del POS (F7).
 * 3. Permisos granulares evaluados contra la matriz sincronizada.
 */
export function hasPermission(user: CashierUser | null, permission: PosPermission): boolean {
  if (!user || !user.active) return false;

  const roleUpper = (user.role || "").toUpperCase();
  const erpRoleUpper = (user.erpRoleCode || "").toUpperCase();

  // 1. Exclusivo para Soporte Técnico / Superadministrador global: Pase maestro (*)
  if (
    roleUpper === "SUPERADMINSAAS" ||
    roleUpper === "SUPERADMIN" ||
    erpRoleUpper === "SUPERADMINSAAS"
  ) {
    return true;
  }

  // 2. Administradores (ADMIN / ADMIN_EMPRESA / perfil Administrador) siempre pueden ingresar a configuración del POS (F7)
  if (permission === "pos:configuracion" && isAdminUser(user)) {
    return true;
  }

  // 3. Verificación estricta de permisos granulares sincronizados desde el ERP
  //    (respeta denegaciones explícitas configuradas por membresía incluso en ADMIN_EMPRESA)
  if (Array.isArray(user.permissions) && user.permissions.length > 0) {
    if (user.permissions.includes("*") || user.permissions.includes(permission)) {
      return true;
    }
    return false;
  }

  // 3. Fallbacks estándar basados en roles cuando el usuario no tiene matriz explícita (modo offline/legacy)
  if (isAdminUser(user)) {
    return true;
  }

  if (user.role === "manager") {
    // El manager no puede entrar a la configuración técnica del POS a menos que tenga el permiso explícito
    return permission !== "pos:configuracion";
  }

  if (user.role === "cashier") {
    // El cajero estándar puede operar, vender, cobrar, consultar catálogo y aperturar/cerrar su turno
    return (
      permission === "pos:operar" ||
      permission === "pos:vender" ||
      permission === "pos:cobrar" ||
      permission === "pos:anular_linea" ||
      permission === "caja:abrir_turno" ||
      permission === "caja:cerrar_turno" ||
      permission === "caja:cuadre" ||
      permission === "caja:movimientos" ||
      permission === "inventario:ver" ||
      permission === "clientes:ver"
    );
  }

  return false;
}
