# Registro de Cambios (Changelog) — Metahabi POS

Todos los cambios notables en este proyecto se documentarán en este archivo.
El formato se basa en [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y este proyecto se adhiere a [Semantic Versioning (SemVer)](https://semver.org/lang/es/).

---

## [0.6.6] - 2026-12-31

### Cambiado
- **Desglose Exacto en Cierre de Turno (Z-Report)**: el cierre de caja ahora envía al ERP por separado las ventas reales por canal (`Efectivo`, `Transferencia`, `Tarjeta` y `Digital`) frente a los abonos de cartera de clientes, junto con el costo histórico de la mercancía vendida para cuadrar la contabilidad al centavo.

### Corregido
- **Sincronización Resiliente de Cierres de Turno**: los cierres de caja pendientes ya no agotan sus reintentos ni quedan detenidos cuando ocurre un corte temporal de internet o un reinicio del servidor ERP, sincronizándose automáticamente apenas regresa la conexión.

---

## [0.6.5] - 2026-12-27

### Cambiado
- **Modal Ajustar Existencias más limpio y claro**: se eliminaron los avisos técnicos y contradictorios al sumar inventario desde el POS, dejando el flujo directo con `+ Sumar (Compra o entrada)` y el motivo `Compra de mercancía` listo por defecto.

---

## [0.6.4] - 2026-12-27

### Agregado
- **Motivo `Compra de mercancía` en Ajustar Existencias (`+ Sumar`)**: permite sumar unidades al stock desde el POS indicando que provienen de una compra, con aviso claro de que no genera asiento contable automático en el ERP para evitar inflar la cuenta de sobrantes (`429553`) y permitir registrar luego la Factura de Compra sin duplicar contabilidad.

---

## [0.6.3] - 2026-12-24

### Agregado
- **Otros Impuestos Adicionales en Crear / Modificar Producto**: nuevo botón desplegable `+ Otros imp.` junto al selector de IVA para configurar **Impoconsumo / ICUI (%)** (`4%`, `8%`, `10%`, `15%`, `20%`) e **Impuesto Saludable / Nominal Fijo ($)** por unidad, con cálculo en vivo `Base + IVA + Otros = PVP Caja` y nota aclaratoria DIAN para evitar doble tributación en productos de reventa.

### Cambiado
- **Selección Explícita de Cliente (`F2`)**: ver los detalles de un cliente ya no lo selecciona automáticamente ni permite cobrar directamente desde la ficha; el cajero debe pulsar explícitamente `✓ Seleccionar Cliente` y cobrar desde la pantalla de Ventas (`F12`), reduciendo errores humanos.

### Corregido
- **Cálculo Inverso Multi-Impuesto (`PVP → Base`)**: al editar productos con IVA combinado con impuesto nominal fijo o impoconsumo en modo *"Con impuestos incluidos"*, ahora se descuenta primero el impuesto fijo y se divide por `(1 + IVA + INC)` para mantener exactitud al centavo entre POS y ERP.

---

## [0.6.2] - 2026-12-24

### Cambiado
- **Modal Ajustar Existencias Rediseñado para Cajero**: se eliminó el desplegable redundante de motivos y se reemplazó por chips contextuales válidos según la acción (`+ Sumar`, `= Corregir`, `- Restar`), con botones rápidos de cantidad (`+1/+6/+12/+24`, `-1/-2/-5/Todo`), vista limpia de stock (`1 → 0 UNIDAD` sin decimales innecesarios) y nota opcional compacta.
- **Selector `Tipo de Producto` en Crear / Modificar Producto**: se movió la elección entre `Físico`, `Servicio` y `Producto Compuesto` a un desplegable claro junto a Categoría y Subcategoría, dejando el encabezado más limpio.

### Corregido
- **Operador Real en Kardex de Inventario (POS → ERP)**: los ajustes de existencias y ediciones de stock ahora envían siempre el usuario activo de la caja (`erpUserId`), con respaldo automático al cajero del turno abierto, mostrando el nombre real del operador en lugar de *"Cajero POS"*.

---

## [0.6.1] - 2026-12-24

### Seguridad
- **Apertura Segura de Cajón con Re-confirmación de PIN (`Shift+F8`)**: al abrir el cajón de dinero sin venta en curso, el sistema solicita por defecto el PIN de 4 dígitos del cajero activo y un motivo obligatorio, con bloqueo temporal de 30 segundos tras 3 intentos fallidos y verificación criptográfica en el backend Rust.
- **Bitácora Local de Aperturas Manuales (`drawer_open_events`)**: cada apertura manual del cajón (autorizada o denegada) queda registrada en SQLite (migración `0059`) con fecha, turno, cajero, motivo y autorizador.

### Agregado
- **Política de Apertura Configurable en Ajustes (`F7`)**: permite elegir entre tres modos según el control de la tienda: *Re-confirmar PIN del cajero activo* (por defecto), *PIN de supervisor/administrador* o *Solo motivo obligatorio*.
- **Indicador de Aperturas Manuales en Cierre de Caja**: el resumen de cierre de turno muestra cuántas veces se abrió el cajón sin venta durante la jornada para facilitar el arqueo.

---

## [0.6.0] - 2026-12-20

### Agregado
- **Modo de Precio Persistente (`base` / `included`)**: cada producto guarda en la base local del POS y sincroniza con el ERP (fuente de la verdad) si su precio se captura con IVA incluido o como precio base sin IVA (migración SQLite `0058`).
- **Búsqueda Multipalabra con `%`**: en el buscador `F10` y el catálogo `F3` ahora puedes buscar combinando varias palabras en cualquier orden con `%` (ej. `coca%600`, `limon%3d`).
- **Medios de Pago Básicos por Defecto**: toda instalación nueva, usuario en modo local o terminal reiniciada carga automáticamente Efectivo, Tarjeta, Transferencia Bancaria, Nequi y Daviplata.
- **Reintento Automático de Contingencia DIAN Tipo 03 e Idempotencia**: el demonio de sincronización retransmite automáticamente las ventas en contingencia e incluye `Emisor NIT` en la tirilla ESC/POS con código QR nativo.
- **Equipo en el Turno en Cierre de Caja**: el resumen de cierre ahora muestra quién abrió el turno, la hora de apertura y el desglose de ventas por cada cajero.
- **Preferencia Persistente de Impresión de Ticket**: el botón `Ticket: SÍ/NO` en el cobro recuerda tu elección entre ventas y reinicios (por defecto inicial en `NO`).

### Cambiado
- **Precios con IVA Incluido (PVP) en Ventas y Buscador `F10`**: la estación de ventas muestra directamente el precio final por unidad con impuestos incluidos (eliminando la columna redundante de IVA) y el buscador `F10` muestra solo el precio final por unidad.
- **Modal Crear / Modificar Producto a Pantalla Completa**: diseño compacto sin scroll innecesario, foto integrada junto a los datos principales, desplegables `<select>` de Categoría y Subcategoría, popovers compactos de Etiquetas y Proveedores, y textos de ayuda claros indicando precios con o sin IVA.
- **Buscador `F10` con Filas Dedicadas**: filas independientes para accesos fijados y etiquetas sin textos redundantes, diferenciando visualmente categorías (`📁`) y etiquetas (`#`).
- **Rediseño de Cerrar Caja a Pantalla Completa**: 2 columnas fijas (resumen siempre visible a la derecha sin empujarse abajo), inputs compactos, lenguaje cotidiano para cajeros y contador de billetes/monedas en modal emergente.

### Corregido
- Conversión automática de Precio Venta y Precio Mayoreo al cambiar el radio de `Modo Precio`, recálculo de utilidad al cambiar la tarifa de IVA y corrección en la serialización de `notes` en la conciliación de cierre de turno hacia el ERP.

---

## [0.5.1] - 2026-12-15

### Agregado
- Conciliación de medios de pago no efectivos en el cierre de turno, con registro de diferencias, justificación y sincronización local/ERP.
- Conteo opcional de efectivo por denominación de billetes y monedas, incluido en el cierre y el comprobante Z.

### Cambiado
- Rediseño adaptable del cierre de caja para ocupar la pantalla y mantener la información organizada en una vista compacta.
- Buscador de productos `F10` a pantalla completa.
- Documentación de atajos de teclado actualizada: `F6` abre reportes y `Shift+F6` o `Ctrl+E` crea un ticket en espera.

### Corregido
- Los descuadres de tarjeta, transferencia y otros medios digitales se concilian sin alterar el arqueo de efectivo ni su asiento contable.
- El resumen por medio de pago incluye los abonos de cartera correspondientes.

---
## [0.5.0] - 2026-12-15

### Agregado
- Tarifas de IVA e impoconsumo por producto y línea de venta, conservadas en la base local del POS.
- Metadatos fiscales DIAN y sincronización de la información tributaria entre POS y ERP.

### Cambiado
- El cálculo y envío de ventas conserva los impuestos desglosados por línea para su procesamiento fiscal en el ERP.

---

## [0.4.15] - 2026-12-14
### Agregado
- **Filtro "Ocultar Agotados" en Búsqueda de Productos (`SearchProductModal.tsx`, `products.rs`, `models/product.rs`, `types/index.ts`)**: nuevo interruptor rápido en la barra de resultados con contador de artículos ocultos, atajo de teclado **`Alt+A`**, preferencia persistente en `localStorage` y estado vacío con botón directo para volver a mostrar los agotados. Los servicios, artículos sin control de stock y productos compuestos con componentes disponibles permanecen siempre visibles.
- **Nombre Real del Cajero en Historial de Compras y Abonos del Cliente (`CustomerModal.tsx`, `customers.rs`, `types/index.ts`)**: las compras fiadas, abonos y movimientos de extracto Kardex sincronizados desde otras cajas/ERP ahora muestran el **nombre real del cajero** que atendió la operación (en lugar del texto fijo *"Otra Caja / ERP"*) y refrescan automáticamente la caché remota al abrir el detalle del cliente.

### Cambiado
- **Cabecera más Limpia en Búsqueda de Productos (`SearchProductModal.tsx`)**: se removió el badge `F10` junto al título **Buscar Producto** para despejar la barra superior.
- **Fechas Legibles en Historial de Clientes (`CustomerModal.tsx`)**: las marcas de tiempo ISO recibidas desde el servidor ahora se muestran formateadas en hora local (`AAAA-MM-DD HH:mm`).

### Corregido
- **Sincronización Multi-Empresa de Consecutivos de Folio de Venta (`auth.rs`, `sales.rs`)**: la terminal ahora sincroniza el último consecutivo real registrado en el ERP (`erp_min_sale_seq`) para evitar colisiones de folios tras reinstalaciones o cambios de equipo, garantizando que las compras fiadas se contabilicen correctamente en la cuenta del cliente y disparen sus notificaciones.

---

## [0.4.14] - 2026-12-13
### Cambiado
- **Rediseño Adaptable de F10 Búsqueda de Productos para Principiantes (`SearchProductModal.tsx`)**: nueva interfaz de 2 paneles con cabecera unificada (buscador protagonista, pestañas de tipo y cambio de vista en 1 sola fila), panel lateral de **Categorías y Subcategorías en acordeón** desplegable en 1 clic (ocultable con `F2`), barra superior unificada con **Favoritos junto a Etiquetas** en chips amplios sin recortes y tarjetas más limpias con placeholder adaptable cuando el producto no tiene foto.
- **Respeto Integral al Tamaño de Fuente del Sistema (`SearchProductModal.tsx`)**: se reemplazaron todos los tamaños fijos en píxeles por escalas relativas `rem` para que etiquetas, categorías, favoritos y tarjetas escalen fielmente según la fuente configurada en Ajustes.

### Agregado
- **Separación Automática de Categorías y Etiquetas por Tipo (`products.rs`, `models/product.rs`, `SearchProductModal.tsx`)**: `list_categories_detailed` calcula conteos independientes para **Productos**, **Servicios** y **Productos Compuestos**; al cambiar de pestaña en F10, el panel de categorías, subcategorías, favoritos y etiquetas muestra únicamente los que tienen ítems de ese tipo.

### Corregido
- **Diferenciación Visual de Pines Fijados y No Fijados (`SearchProductModal.tsx`)**: se reemplazó el emoji fijo por un icono vectorial `PinIcon` (relleno y vertical en pastilla resaltada al fijar vs contorno gris inclinado cuando no está fijado).

---

## [0.4.13] - 2026-12-13
### Agregado
- **Sincronización Inmediata y Bidireccional Completa de Categorías (`0054_categories_needs_erp_upload.sql`, `products.rs`, `sync/catalog.rs`, `TaxonomyManagementModal.tsx`, `ProductsPage.tsx`)**: al crear, renombrar, mover o activar/desactivar una categoría o subcategoría desde el POS, ahora se marca pendiente con `needs_erp_upload = 1` y se sincroniza automáticamente en segundo plano hacia Metahabi ERP al instante (sin bloquear el modo Offline-First).

### Corregido
- **Protección de Cambios Locales en Categorías durante Sync (`sync/catalog.rs`, `sync/daemon.rs`)**: las categorías creadas, editadas o reactivadas localmente se preservan frente a descargas de catálogo hasta confirmar su sincronización con el ERP, y la eliminación de categorías sin productos notifica de inmediato a todas las pantallas abiertas.

---

## [0.4.12] - 2026-12-13
### Agregado
- **Selector Visual de Categorías y Subcategorías por Chips (`ProductsPage.tsx`)**: nueva tarjeta interactiva **Categoría del Producto** dentro del modal Crear/Modificar Producto con buscador rápido, chips seleccionables estilo Etiquetas, subcategorías automáticas en 1 clic, reactivación o creación rápida al vuelo desde el buscador y actualización en vivo de etiquetas sugeridas.
- **Gestión Dinámica de Categorías y Etiquetas (`TaxonomyManagementModal.tsx`, `api.ts`)**: soporte para crear subcategorías desde el POS (selector de categoría padre), activación/desactivación con 1 clic en la tabla y propagación reactiva instantánea a todas las pantallas abiertas (Catálogo y Búsqueda F10).

### Cambiado
- **Estandarización a "Producto Compuesto" en todo el POS (`ProductsPage.tsx`, `SearchProductModal.tsx`, `SalesStationPage.tsx`, `images.ts`, `products.rs`, `sales.rs`, `excel_io.rs`, `reservations.rs`)**: se renombraron todas las etiquetas visibles, pestañas, badges, alertas, exportación Excel e imagen predeterminada de "Combo / Kit" a **Producto Compuesto** / **Productos Compuestos**.

### Corregido
- **Sincronización Bidireccional de Categorías POS ↔ ERP (`sync/catalog.rs`, `sync/daemon.rs`)**: las categorías creadas localmente en el POS (`erp_id IS NULL`) ahora se suben automáticamente al ERP y nunca son desactivadas por la sincronización en segundo plano; además se preserva la categoría y etiquetas locales cuando existen cambios pendientes de subir (`needs_erp_upload = 1`).
- **Estabilidad del Filtro de Búsqueda F10 (`SearchProductModal.tsx`)**: se eliminó la fuga de listeners asíncronos de `catalog-updated` que reiniciaba los resultados filtrados tras unos segundos mientras el cajero escribía.

---

## [0.4.11] - 2026-12-13
### Corregido
- **Permisos en Gestor de Categorías y Etiquetas (`TaxonomyManagementModal.tsx`)**: se corrigió el bloqueo que impedía crear o editar categorías y etiquetas incluso con PIN de Administrador o Supervisor; ahora valida correctamente perfiles administradores y los permisos oficiales sincronizados desde Metahabi ERP (`catalogo:categorias`, `catalogo:etiquetas`, `productos:crear`, `productos:editar`).

---

## [0.4.10] - 2026-12-13
### Agregado
- **Comprobantes Térmicos ESC/POS para Devoluciones y Ventas Remotas (`printers.rs`, `ReceiptModal.tsx`, `SaleReturnModal.tsx`)**: nuevos comandos `print_sale_return_ticket` y `print_sale_receipt_snapshot` que permiten imprimir comprobantes térmicos de devoluciones, estados de cuenta y reimpresiones fieles de ventas consultadas en la nube desde otras cajas.
- **Control de Permisos de Crédito en Clientes (`CustomerModal.tsx`, `permissions.ts`)**: la edición de cupo y días de crédito en clientes ahora respeta los permisos granulares (`clientes:credito` / `clientes:editar` / Administrador).

### Cambiado
- **Reimpresión Segura sin Apertura de Cajón (`ReceiptModal.tsx`, `printers.rs`)**: al reimprimir tickets de venta o compras fiadas se desactiva la apertura automática del cajón monedero, se marca claramente como copia/reimpresión, se oculta el encabezado legacy de ejemplo cuando existen datos reales del negocio y solo se incrementa el contador de reimpresión si el envío a la impresora fue exitoso.
- **Actualización de Saldo y Cupo en Cobro (`CobroModal.tsx`)**: al abrir el modal de cobro con un cliente seleccionado se refresca su saldo y cupo desde SQLite y el ERP para evitar cobros a crédito sobre datos cacheados.

### Corregido
- **Devoluciones sobre Ventas a Crédito y Protección Anti-Doble Devolución (`sales.rs`, `SaleReturnModal.tsx`, `outbox.rs`)**: las devoluciones sobre ventas fiadas cruzan automáticamente el saldo de cartera del cliente, calculan con exactitud cantidades disponibles, impuestos y descuentos proporcionales y sincronizan la cola Outbox con integridad.
- **Consistencia de Cartera y Abonos Multi-Caja (`customers.rs`, `sync/customers.rs`)**: validación estricta de turno abierto para registrar abonos, reconciliación segura frente a excedentes históricos y bloqueo contra cobros duplicados por caché desactualizado.

---

## [0.4.9] - 2026-12-10
### Cambiado
- **Rediseño de Tarjetas de Productos en Búsqueda F10 (`SearchProductModal.tsx`)**: imágenes protagonistas mucho más grandes y de borde a borde (`h-44 sm:h-48`) para identificar artículos al instante en mostrador, badge flotante de categoría/tipo, indicador `Enter Agregar` en la tarjeta activa, metadatos compactos (`SKU` + etiquetas) y pie de tarjeta limpio con **PVP + impuesto** a la izquierda y **cantidad existente** con semáforo de stock (`• X UND`, `⚠ X UND`, `AGOTADO`) a la derecha, 100% adaptable a modo día y noche.

---

## [0.4.8] - 2026-12-10
### Corregido
- **Soporte Multi-Tenant para Todos los Dominios Personalizados en Metahabi (`security.rs`, `auth.rs`, `PairingScreen.tsx`)**: la política de URL en producción (`validate_erp_url` / `enforce_erp_url_policy`) ahora permite cualquier dominio público HTTPS válido registrado en Metahabi (como `cmegalider.com` y cualquier dominio propio de cliente), evitando redirecciones silenciosas a `metahabi.com` y desconexiones inesperadas de cajas vinculadas.
- **Errores Explícitos al Vincular URLs Inválidas (`auth.rs`)**: `pair_terminal_code`, `pair_terminal_login` y `reconnect_terminal` ahora devuelven un mensaje claro si la URL incumple HTTPS o usa hosts no válidos, en lugar de redirigir en silencio.
- **Persistencia de URL en Pantalla de Vinculación (`PairingScreen.tsx`)**: la pantalla de vinculación ahora conserva correctamente el dominio personalizado cuando la terminal estuvo vinculada previamente.

### Seguridad
- **Política HTTPS Anti-SSRF (`security.rs`)**: se mantiene el bloqueo estricto en producción contra HTTP sin cifrar, credenciales embebidas (`@`), parámetros/fragmentos (`?`, `#`), direcciones IP literales (IPv4/IPv6) y dominios locales/reservados (`localhost`, `.local`, `.internal`, `.lan`).

---

## [0.4.7] - 2026-12-09
### Agregado
- **Búsqueda Facetada Contextual de Etiquetas en F10 (`SearchProductModal.tsx`, `products.rs`)**: al seleccionar una categoría o subcategoría (ej. `Despensa y Mercado › Panadería`), el filtro de etiquetas y la nueva barra de chips rápidos muestran **únicamente las etiquetas disponibles en los productos de esa categoría** con su conteo real, facilitando la búsqueda en mostrador sin conocimientos técnicos.
- **Etiquetas Sugeridas de 1 Clic por Categoría y Subcategoría (`0053_category_suggested_tags.sql`, `catalog.rs`, `ProductsPage.tsx`, `TaxonomyManagementModal.tsx`)**: sincronización offline-first de `etiquetasSugeridas` desde Metahabi ERP y chips de 1 clic al editar productos para agilizar la clasificación sin errores de digitación.

### Corregido
- **Coincidencia Exacta de Etiquetas (`pos_has_tag` en `db/mod.rs`)**: el filtro por etiqueta ahora compara por token exacto (insensible a tildes y mayúsculas), eliminando falsos positivos de subcadenas (ej. filtrar `Pan` ya no retorna productos etiquetados como `Empanada`).
- **Auto-limpieza de Etiqueta Contextual (`SearchProductModal.tsx`)**: al cambiar de categoría, si la etiqueta activa no existe en el nuevo contexto, se limpia automáticamente para evitar pantallas vacías accidentales.

### Seguridad
- **Endurecimiento Local de Terminal (`security.rs`, `auth.rs`, `license.rs`, `shifts.rs`, `erp_client.rs`)**: cifrado de credenciales locales con DPAPI en Windows, bloqueo progresivo ante intentos fallidos de PIN, política estricta HTTPS en producción y control de vigencia offline al abrir turnos.

---

## [0.4.6] - 2026-12-08
### Agregado
- **Historial Multi-Caja 100% Cloud Bajo Demanda (`RecentSalesModal.tsx`, `sales.rs`)**: la pestaña **"Todas las Cajas"** ahora consulta directamente la API de Metahabi ERP sin descargar ni almacenar ventas de otras terminales en SQLite local, con paginación incremental (**Cargar más**), debounce de búsqueda (300 ms) y carga bajo demanda de los productos reales de cada venta para vista previa y reimpresión fiel.

### Cambiado
- **Estados claros de conectividad y licencia Cloud (`RecentSalesModal.tsx`, `license.rs`)**: se diferencian explícitamente los estados de *Sin plan Cloud*, *Terminal sin vincular* y *Sin conexión a la nube* (con botón **Reintentar** y regreso directo a *Esta Caja*).

### Seguridad
- **Triple cerrojo de acceso Cloud (`permite_sync_cloud`)**: bloqueo preventivo en UI y backend Rust (`list_remote_sales`, `get_remote_sale_detail`) respaldado por validación HTTP `402` en el ERP, impidiendo consultas multi-caja en planes sin acceso Cloud.

---

## [0.4.5] - 2026-12-08
### Agregado
- **Selector de Categorías y Subcategorías 100% Navegable por Teclado en F10 (`SearchProductModal.tsx`)**: nuevo panel desplegable en 2 columnas (`Categorías` → `Subcategorías`) con atajo directo **`F2`**, navegación con flechas (`↑↓` para moverse, `→` para entrar a subcategorías, `←` para volver a categorías), `Enter` para filtrar, `P` para fijar en `Frecuentes` (`Alt+1..9`) y visualización jerárquica `Categoría › Subcategoría` en la tabla de productos.

---

## [0.4.4] - 2026-12-08
### Corregido
- **Limpieza Automática de Categorías Obsoletas (`catalog.rs`)**: al sincronizar el catálogo con Metahabi ERP, las categorías locales que fueron renombradas o eliminadas en el ERP ahora se desactivan automáticamente (`active = 0`) para reflejar fielmente la jerarquía oficial de Categorías y Subcategorías.

---

## [0.4.3] - 2026-12-08
### Agregado
- **Categorías y Subcategorías en 2 Niveles (`0052_categories_subcategories.sql` / `catalog.rs` / `products.rs`)**: sincronización jerárquica en 2 pasadas desde Metahabi ERP (categorías principales y subcategorías), preservando todas las categorías actuales intactas. Al filtrar por una categoría principal en catálogo/búsqueda, el POS incluye automáticamente los productos de sus subcategorías.

### Corregido
- **Protección Anti-Duplicados en Abonos de Cartera (`0051_customer_payments_client_tx_id.sql` / `customers.rs` / `CustomerModal.tsx`)**: cada intento de abono ahora utiliza una clave de idempotencia única (`client_tx_id`), bloqueo serializado en Rust y protección anti-ráfaga de 10 segundos para impedir que un mismo abono se registre más de una vez.
- **Idempotencia Estable en Ventas y Compras a Crédito (`SalesStationPage.tsx`)**: el identificador de transacción (`clientTxId`) ahora permanece estable por huella de ticket/cobro ante reintentos, reforzando la prevención de cobros duplicados.

---

## [0.4.2] - 2026-12-07
### Agregado
- **Pantalla Completa de Transición al Iniciar Turno (`ShiftStartOverlay.tsx`)**: nueva animación de bienvenida a pantalla completa con el emblema de Metahabi POS en anillo orbital, folio de turno, base inicial, barra de progreso secuencial y cierre instantáneo con tecla o clic.

### Cambiado
- **Nuevo Diseño Compacto de Pantalla de Operadores (`CashierLockScreen.tsx`)**: interfaz renovada en 2 columnas sin scroll vertical ni icono de candado, con reloj en vivo en el encabezado, tarjetas con selección activa en esmeralda y teclado numérico de PIN integrado con botón `Entrar`.
- **Apertura de Caja y Turno Adaptada al Tema (`OpenShiftModal.tsx`)**: adaptación completa a modo claro y modo oscuro acorde a la identidad visual de Metahabi POS.

### Seguridad
- **Endurecimiento de Permisos RBAC por Perfil (`permissions.ts`, `SalesStationPage.tsx`, `ProductsPage.tsx`, `RecentSalesModal.tsx`)**:
  - Apertura manual de cajón (`Shift+F8`) restringida exclusivamente al perfil de Administrador.
  - Movimientos de caja (`Shift+F7`) habilitados para Cajero POS, Supervisor y Administrador con turno abierto.
  - Devoluciones en Historial (F5) protegidas con el permiso `pos:anular` (reimpresión y consulta disponibles para todos).
  - Pedidos a Proveedores (F8) restringido a `compras:ver` o `inventario:ajustar`.
  - Catálogo (F3) e Inventario (F4) ocultan costos, márgenes y botones de edición/ajuste cuando el perfil no cuenta con `inventario:costos` o `inventario:ajustar`.

---

## [0.4.1] - 2026-12-06
### Agregado
- **Apertura de Cajón Configurable por Medio de Pago (`0048_payment_methods_open_drawer.sql` / `SettingsPage.tsx`)**: ahora cada terminal puede activar o desactivar individualmente si un medio de pago dispara el cajón monedero (**`💵 Abre cajón`** / **`🔒 No abre cajón`**) desde **Configuración (F7) → Medios de Pago**. Por defecto solo los medios de tipo efectivo abren el cajón; Nequi, Daviplata, Datáfono y Crédito Directo permanecen desactivados y la configuración local se conserva al sincronizar con el ERP.

### Cambiado
- **Precio de Venta Final (PVP con IVA incluido) en Búsqueda F10 y Catálogo F3 (`SearchProductModal.tsx` / `ProductsPage.tsx` / `pricing.ts`)**: las pantallas de búsqueda y catálogo ahora muestran el precio final al público con IVA e impuesto fijo incluidos (manteniendo la base gravable interna para facturación y contabilidad), junto con un subtítulo discreto de base + tarifa de IVA cuando aplica.
- **Control Unificado de Pulso RJ11 en Ventas y Abonos (`printers.rs` / `SalesStationPage.tsx` / `CustomerModal.tsx`)**: tanto la impresión de tickets térmicos como el pulso directo al cajón respetan la configuración `open_drawer` de los medios usados (en pagos mixtos abre si al menos un medio lo requiere o si hay vueltas en efectivo).

---

## [0.4.0] - 2026-12-06
### Agregado
- **Confirmación Heroica de Abonos (`AbonoSuccessOverlay.tsx`)**: nueva ventana central `¡Abono Registrado!` con animación fluida de 3 segundos, cierre instantáneo con cualquier tecla sin propagarse al modal subyacente, monto abonado, saldo anterior, saldo restante y cambio/vuelto.
- **Formulario de Abono Homologado con Logos ERP (`CustomerModal.tsx`)**: selección de medios de pago sincronizados desde Metahabi ERP con logos y colores oficiales, navegación 2D por flechas (`← ↑ → ↓`), cálculo de billete entregado y cambio en efectivo, apertura de cajón monedero y ticket térmico opcional (`[Ctrl+P] Ticket: NO` por defecto).
- **Impresión y Reimpresión de Comprobante de Abono (`printers.rs` / `CustomerModal.tsx`)**: nuevo comando ESC/POS `print_customer_payment_ticket` y botón de reimpresión directa en el `Historial de Abonos`.
- **Movimientos de Caja en Turno (`CashMovementModal.tsx` / `0047_cash_movements.sql`)**: registro de ingresos y egresos de efectivo durante el turno con sincronización automática al ERP y consolidación en el cierre de caja (`CloseShiftModal`).

### Cambiado
- **Sincronización Multi-Caja más Rápida (`daemon.rs`)**: sincronización incremental de clientes y cartera cada 10 segundos para reflejar saldos actualizados en todas las terminales de la sucursal.

### Corregido
- **Fuente Única de Cartera y Protección Anti-Doble-Cobro (`customers.rs`)**: verificación previa contra el ERP y despacho inmediato de la cola local antes de confirmar un abono, impidiendo cobrar dos veces una misma deuda entre distintas cajas y corrigiendo el desajuste que bloqueaba abonos cuando el saldo local en SQLite estaba desactualizado o existían excedentes históricos.

---
## [0.3.1] - 2026-12-01
### Corregido
- **Abonos de Cartera (CxC) en Zona Horaria UTC (`0046` / `customers.rs` / `outbox.rs`)**:
  - Se normalizaron las fechas históricas de `customer_payments` a UTC (`0046_fix_customer_payments_utc_and_method.sql`) y se corrigió el envío ISO-8601 UTC (`Z`) hacia el ERP, evitando el desfase de `-5h` que provocaba la anulación de abonos recientes al reconciliar el saldo del cliente.
- **Medios de Pago y Cierre de Turno (`shifts.rs` / `customers.rs`)**:
  - Se preserva el nombre y tipo real del medio de pago (`EFECTIVO`, `TARJETA`, `DIGITAL`, `BANCO`) en cada recibo de abono, evitando que abonos por datáfono, transferencia o digitales se sumen al efectivo esperado del cajón de dinero.
- **Experiencia de Cobro y Conciliación Local (`CustomerModal.tsx`)**:
  - Se eliminó la restricción de múltiplos de `$100` en el campo de abono (permitiendo abonar saldos exactos desde `$0.01`), se actualizó el saldo local de forma inmediata sin sobrescribir abonos pendientes en cola y se disparó la sincronización inmediata tras registrar el pago.
- **Unicidad de Folios e Impresión (`customers.rs` / `printers.rs`)**:
  - Folios de recibo irrepetibles (`REC-{CAJA}-{YYYYMMDDHHMM}-{seq}`) con fallback seguro y formato horario local consistente en tirillas de extracto de cliente.

---
## [0.3.0] - 2026-11-28
### Agregado
- **Módulo de Pedidos a Proveedores y Proyección Inteligente de Compras (`OrdersPage` / `orders.rs`)**:
  - Proyección inteligente v2 en unidades netas con manejo de valores atípicos (*outliers*), productos nuevos, colchón anti-vencimiento y vida útil en días (`shelf_life_days`).
  - Ciclo de vida completo Offline-First: creación de borradores editables/eliminables, pedidos programados con fecha objetivo (`scheduled_date`), envío por WhatsApp/ERP y recepción con verificación de cantidades e ingreso automático al Kardex (`purchase_receipt`).
  - Gestión de relación Producto ↔ Proveedores con sincronización bidireccional protegida contra sobrescritura mientras existan cambios pendientes en cola.
- **Control de Vencimiento y Vida Útil de Productos**: nuevas migraciones SQLite `0043` (`expiration_date`) y `0044` (`shelf_life_days`) integradas en el catálogo y proyecciones de compra.
- **Doble Conexión SQLite WAL (`Db::read_conn`)**: conexión dedicada en modo solo lectura (`SQLITE_OPEN_READ_ONLY` + `PRAGMA query_only = ON`) para lecturas concurrentes de mostrador sin bloqueos durante la sincronización en segundo plano.
- **Cliente HTTP Unificado (`erp_client.rs`)**: pool compartido de conexiones `reqwest::Client` gestionado en Tauri y resolución determinista de configuración (`resolve_erp_config`).

### Cambiado
- **Modularización del Motor de Sincronización (`commands/sync/`)**: refactorización en módulos especializados (`daemon`, `outbox`, `catalog`, `inventory`, `reservations`, `customers`) con despacho ordenado (`product_suppliers` → `purchase_order` → `purchase_order_status`) y componente 6 en deltas de stock pendiente para recepciones de pedidos.
- **Endurecimiento de Migraciones SQLite (`0040`–`0045`)**: `sync_queue` con restricción flexible `CHECK(length(trim(entity_type)) > 0)` y tolerancia heredada restringida estrictamente a migraciones antiguas (`<= 40`).

### Seguridad
- **Licenciamiento y Cerrojo Cloud (`permite_sync_cloud` / HTTP 402)**: `validate_license` valida `data.activo` y sincroniza `permite_sync_cloud`; el daemon de sincronización pausa automáticamente los ciclos cloud ante HTTP `402 Payment Required` sin interrumpir la operación Offline-First ni reintentar cada 10 segundos.

---

## [0.2.22] - 2026-11-25
### Agregado
- Auto-scroll sincronizado con las teclas `↑` / `↓` y listado completo sin recortes en Gestión de Clientes y Cartera (`CustomerModal` / `customers.rs`).
- Borrado instantáneo del buscador de Productos (Catálogo y Existencias) mediante la tecla **Suprimir (`Delete`)** y limpieza automática al guardar cambios de un producto.

### Cambiado
- Impresión de ticket desactivada por defecto en cada venta (`Ticket: NO`): solo imprime cuando el cajero selecciona manualmente **`Ticket: SÍ`** (`Ctrl+P`) para esa venta, manteniendo intacta la apertura automática del cajón monedero.
- El buscador de productos ahora reemplaza automáticamente el código anterior al escanear un nuevo código de barras, evitando concatenaciones.

---

## [0.2.21] - 2026-11-25
### Agregado
- Nueva notificación central de confirmación de venta **Sello Heroico** (`SaleSuccessOverlay`): aparece en el centro de la pantalla durante 3 segundos con barra de progreso animada en el color del medio de pago, total tabular, cambio o cargo a crédito, y cierre instantáneo al escanear o presionar cualquier tecla.
- Sincronización de color e imagen/logo de medios de pago desde Metahabi ERP (migración SQLite `0039_payment_methods_color_and_image.sql`), con logos vectoriales por defecto offline para Efectivo, Nequi, Daviplata, Datáfono/Tarjetas, Transferencia, Crédito Directo y Pago Mixto.
- Indicador visual del método de pago de la última venta en la barra inferior de la estación de caja, con el color sincronizado del medio utilizado.

### Cambiado
- `CobroModal`: los botones de selección de medio de pago ahora muestran el logo y el color configurados desde el ERP (solo lectura en caja).
- Flujo de cobro a crédito en un solo paso: al confirmar **`✓ Cobrar [Enter]`** desde la ficha del cliente (`CustomerModal`) con productos en el carrito, la venta se registra directamente sin volver a pedir confirmación en `CobroModal`.
- Estandarización tipográfica en unidades `rem` en Gestión de Clientes y Cartera (`CustomerModal`) para respetar de forma uniforme el tamaño de letra configurado en el POS.

---

## [0.2.20] - 2026-11-19
### Agregado
- Motor matemático puro de precios y rentabilidad (`src/lib/pricing.ts`) en centavos enteros y puntos base: cálculo de costo unitario por caja/paca/canasta, margen, markup, desglose de IVA y valoración de inventario.
- Calculadora avanzada de precios, utilidad y rentabilidad integrada directamente en el catálogo de productos (`ProductsPage.tsx`).

### Cambiado
- Mejoras en el diálogo de confirmación (`ConfirmModal.tsx`), módulo de clientes (`CustomerModal.tsx`) y estación de ventas (`SalesStationPage.tsx`).
- Sincronización bidireccional de productos locales pendientes (`needs_erp_upload = 1`) ahora incluye `erp_id` y `updated_at` para evitar colisiones y preservar referencias exactas con el ERP (`sync.rs`).

---

## [0.2.19] - 2026-11-16
### Corregido
- Sincronización horaria exacta con el reloj del computador: conversión unificada `COALESCE(datetime(col, 'localtime'), col)` en listado de últimas ventas, turnos de caja, kardex e historial de abonos.
- Resuelto desfase de +5 horas en visualización de tickets locales en `RecentSalesModal` mediante normalizador de timestamps local/UTC (`formatSaleDate`).
- Corrección del filtro de corte de "Ventas de Hoy" (`date(created_at, 'localtime') = date('now', 'localtime')`), evitando que las ventas del día desaparezcan después de las 7:00 PM por cruce de día en UTC.
- Alineación del runtime del servidor ERP a la zona horaria `America/Bogota` (GMT-5).

---

## [0.2.18] - 2026-11-16
### Agregado
- Consulta y buscador de ventas multicaja en la nube (`RecentSalesModal` F5) con selector de ámbito `[ Esta Caja (Local) | Todas las Cajas (Nube) ]`, permitiendo consultar e imprimir tickets emitidos en cualquier terminal de la empresa.
- Sincronización y caché local persistente (`customer_remote_movements`) de compras anotadas a crédito, ítems y abonos de todos los clientes en todas las cajas conectadas.
- Despacho prioritario de cuentas de clientes y ventas a crédito en la cola `sync_queue` con bloqueo anti-concurrencia atómico (`OutboxDispatchGuard`).

### Corregido
- Protección anti-duplicados en Kardex y contabilidad mediante candado transaccional PostgreSQL (`pg_advisory_xact_lock`) por folio, impidiendo que reintentos de red multipliquen salidas de inventario.
- Purga y saneamiento de 5.512 movimientos duplicados en Kardex y restitución de 6.157 unidades físicas en el inventario de bodegas.
- Reactivación automática de clientes, ventas a crédito y abonos retenidos por timeout de red sin envío a Dead-Letter.
- Reconciliación cronológica de saldos de cartera entre cajas conectadas y el ERP.

---

## [0.2.17] - 2026-11-16
### Agregado
- Búsqueda de productos insensible a mayúsculas, minúsculas, tildes y `ñ` (`pos_norm`) en catálogo y modal F10.
- Validación estricta y visual de cupo de crédito disponible en cobro simple y mixto, bloqueando ventas cuando el cupo es `$0` o insuficiente.
- Sincronización multi-caja del historial detallado de compras y productos anotados a crédito por cliente.

### Corregido
- Corrección de bloqueo HTTP 403 al consultar movimientos remotos de cartera (`User-Agent` oficial en peticiones HTTP).
- Aislamiento del foco de teclado entre el modal de clientes y el modal de cobro para impedir que la edición del cupo altere el importe del cobro.
- Auto-recuperación de ventas y abonos retenidos en `sync_queue` y exclusión de elementos fallidos en el cálculo de deltas de stock local.
---

## [0.2.16] - 2026-11-16
### Agregado
- Corrección de desincronización de inventario multi-caja, protección de cantidad y sincronización completa al inicio

### Cambios recientes
- fix(sync,customers): ignorar ajustes rechazados en deltas, limite de stock, catalogo completo al inicio y clientes
---
## [0.2.15] - 2026-11-16
### Agregado
- Sincronización incremental de inventario entre cajas y edición de productos sin stock

### Cambios recientes
- fix(sync,products): incremental catalog sync, delta trigger and zero-stock edits
---
## [0.2.14] - 2026-11-15
### Agregado
- Mejoras en modales y estación de ventas

### Cambios recientes
- fix(ui): mejoras en modales y estacion de ventas
---
## [0.2.13] - 2026-11-15
### Agregado
- Sincronización de cantidades agregadas desde edición/ajuste y navegación con flechas en modales

### Cambios recientes
- fix(sync,ui): sincronizar deltas de stock al editar producto, proteger ajustes pendientes y navegar botones con flechas
---
## [0.2.12] - 2026-11-14
### Agregado
- Corrección de error FOREIGN KEY al procesar ventas y User-Agent en sincronización ERP

### Cambios recientes
- fix(sales,sync): resolver llaves foraneas de bodega/usuario/cliente y enviar User-Agent en sync
---
## [0.2.11] - 2026-11-14
### Agregado
- Sincronización multi-caja de clientes y cartera CxC, corrección de apertura (migración 0038) y cuadre de cierre Z-Report

### Cambios recientes
- feat(customers): sincronizacion multi-caja de clientes, saldos CxC, edicion y movimientos
- fix(shifts): enviar totales autoritativos y drenar ventas pendientes antes del cierre Z-Report
- fix(migrations): hacer migracion 0038 segura frente a restricciones FK, UNIQUE y NOT NULL en cajas reales
- chore(release): v0.2.10 - Habilitar reparacion del sistema en instalador Windows MSI
- feat(installer): habilitar boton Reparar en instalador MSI y Configuración de Windows
- chore(release): v0.2.9 - Sincronizacion de deltas multi-caja, atajos en articulo comun y ordenamiento en Kardex
- feat(pos): sincronizacion deltas inventario multi-caja, atajos + - en articulo comun y ordenamiento de columnas
---
## [0.2.10] - 2026-11-13
### Agregado
- Habilitar reparacion del sistema en instalador Windows MSI

### Cambios recientes
- feat(installer): habilitar boton Reparar en instalador MSI y Configuración de Windows
---
## [0.2.9] - 2026-11-13
### Agregado
- Sincronizacion de deltas multi-caja, atajos en articulo comun y ordenamiento en Kardex

### Cambios recientes
- feat(pos): sincronizacion deltas inventario multi-caja, atajos + - en articulo comun y ordenamiento de columnas
---
## [0.2.8] - 2026-11-09
### Agregado
- Sincronizacion bidireccional automatica de clientes y cupos de credito con el ERP

### Cambios recientes
- feat(customers): sincronizacion bidireccional automatica de clientes y cupos de credito con el ERP
---
## [0.2.7] - 2026-11-09
### Agregado
- Kardex multi-bodega automatico y sincronizacion multi-caja en tiempo real

### Cambios recientes
- feat(kardex): auditoria multi-bodega con filtro temporal y sincronizacion automatica multi-caja
---
## [0.2.6] - 2026-11-07
### Agregado
- Optimización de búsqueda de productos F10 con scroll infinito y carga progresiva

### Cambios recientes
- feat(perf): optimizar busqueda de productos con scroll infinito y carga progresiva paginada
- fix(ui): cambiar boton de desvincular por enlace en el footer junto a buscar actualizacion
---
## [0.2.5] - 2026-11-07
### Agregado
- Desvinculación directa en login y auto-detección de cajas eliminadas

### Cambios recientes
- fix(auth): permitir desvincular con turno activo, boton desvincular en pantalla de login y auto-desvinculacion si caja fue eliminada en ERP
---
## [0.2.4] - 2026-11-07
### Agregado
- Botones de texto Ver y Devolución en Historial de Ventas

### Cambios recientes
- feat(ui): botones normales con texto 'Ver' y 'Devolución' en Historial de Ventas
---
## [0.2.3] - 2026-11-07
### Agregado
- Interceptor global de lector de codigos y auto-enfoque continuo en inventario y ventas

### Cambios recientes
- fix(scanner): interceptor global de escaner y auto-enfoque indestructible en inventario y ventas
---
## [0.2.2] - 2026-11-07
### Agregado
- Limpieza de filtro tras escaneo en inventario y barra de navegacion compacta dinamica

### Cambios recientes
- feat(pos): limpieza automatica de filtro de escaneo en inventario y barra de navegacion compacta dinamica
---
## [0.2.1] - 2026-11-06

### Agregado
- **Gestión Integral de Compras a Crédito y Cartera de Clientes (`CustomerModal.tsx` y `customers.rs`):**
  - **Pestaña Dedicada de Compras Anotadas (Fiados):** Visualización inmediata de todos los tickets y facturas cargadas a la cuenta de crédito del cliente, con fecha/hora, cajero, desglose de pagos de contado en compras mixtas y monto total fiado.
  - **Acordeón Desplegable de Productos:** Consulta detallada en 1 clic de los productos específicos adquiridos en cada compra fiada (cantidades, unidades, precios unitarios y subtotales por renglón).
  - **Reimpresión Rápida de Comprobantes:** Botón directo para reimprimir el ticket térmico de cualquier compra a crédito (`printSaleTicket`) para resolver dudas con el cliente en mostrador.
  - **Pestaña de Historial de Abonos:** Lista cronológica de recibos de caja emitidos (`REC-...`) con medio de pago, referencias y nuevo saldo resultante.
  - **Pestaña de Extracto Kardex Unificado:** Vista combinada cronológica de cargos (+) por compras fiadas y abonos (-) en caja con balance continuo.
- **Extracto Térmico de Cartera ESC/POS (`print_customer_statement` en `printers.rs`):**
  - Impresión física en tirilla térmica de 80mm/58mm del estado de cuenta del cliente, detallando saldo deudor, cupo autorizado y disponible, últimas compras fiadas con productos, últimos abonos recibidos y línea para firma de conformidad.
- **Optimización de Índices de Base de Datos Local (`0035_customer_sales_indexes.sql`):** Índice compuesto `idx_sales_customer_created` sobre `sales(customer_id, created_at DESC)` para consultas instantáneas en arquitectura Offline-First.

---

## [0.2.0] - 2026-11-05

### Agregado
- **Módulo de Inteligencia y Reportes de Ventas (`SalesReportsPage.tsx` y `reports.rs`):**
  - **Atajo Dedicado `F8` y Control de Acceso RBAC:** Nuevo acceso directo a analítica comercial protegido por permisos (`reportes:ver`, `pos:reportes` o `inventario:costos`), preservando el cajón monedero mediante `Shift+F8` y manteniendo los tickets activos intactos al conmutar entre vistas.
  - **Filtros de Período Dinámicos:** Consultas conmutables para *Hoy*, *Ayer*, *Día específico*, *Mes Actual*, *Mes Anterior* y *Rango Personalizado*, combinables con filtros adicionales por *Cajero* y *Categoría*.
  - **Tarjetas KPI Comerciales:** Resumen instantáneo de *Ventas Netas* (con porcentaje de crecimiento versus período previo), *Ganancia Estimada y Margen %* (respetando permisos de costos), *Tickets Emitidos* y *Ticket Promedio*.
  - **Detector de Hora Pico Comercial:** Identificación automática de la franja horaria de mayor facturación y afluencia de clientes en el período consultado.
  - **Gráficos SVG Interactivos Dinámicos:**
    - Gráfico de barras y curva suavizada del flujo horario (24 horas) con tooltip flotante detallado por franja.
    - Conmutador de evolución temporal *Día por Día* para rangos multifecha.
    - Gráfico de dona y barras progresivas de participación para *Categorías Más Vendidas*.
    - Anillos de distribución y recaudo por *Medios de Pago* y resumen de rendimiento por *Cajero*.
  - **Tabla de Productos Más Vendidos:** Visualización con miniaturas, búsqueda instantánea en vivo y ordenamiento configurable por *Total $*, *Unidades vendidas* y *Margen de utilidad*.
  - **Tarjeta de Proyección del Siguiente Período:** Motor estadístico de estimación con nivel y tendencia ponderados (Holt) sobre los últimos períodos, cálculo de rango esperado (conservador y optimista), utilidad proyectada, tickets estimados, meta operativa diaria/horaria e indicador de confianza según historial disponible.
- **Optimización de Índices de Base de Datos Local (`0034_sales_analytics_indexes.sql`):** Creación de índices compuestos sobre `sales(status, created_at)`, `sales(user_id, created_at)` y `payments(sale_id, method)` para responder consultas analíticas en milisegundos bajo arquitectura Offline-First.
---
## [0.1.15] - 2026-11-03

### Agregado
- **Confirmación y Notificación de Resultado en Devoluciones (`SaleReturnModal.tsx` y `ModalRoot.tsx`):**
  - **Diálogo de Confirmación Previa (`ConfirmModal`):** Antes de emitir una Nota Crédito / Devolución, el POS despliega un resumen claro con el folio original, cantidad de artículos y unidades, medio de reembolso, motivo y monto total a reembolsar, permitiendo confirmar (`Sí, Confirmar Devolución`) o cancelar (`No, Cancelar`).
  - **Notificación de Resultado (`AlertModal`):** Al completarse la devolución, se presenta una confirmación visual con el folio generado y el valor reembolsado, o un aviso detallado en caso de error.
  - **Prioridad de Capas en Modales (`z-[100]`):** Elevación de jerarquía visual en `ModalRoot.tsx` para asegurar que los diálogos de confirmación y alerta se muestren siempre sobre el historial de ventas y el formulario de devoluciones.
- **Prueba Unitaria de Venta de Última Unidad en Stock Crítico (`sync.rs`):** Inclusión de `test_sale_of_last_single_unit_when_low_stock_succeeds` verificando que productos con `stock = 1.0` se facturen y descuenten a `0.0` sin bloqueos por políticas offline o ajustes locales pendientes.
- **Reconexión Silenciosa y Auto-Recuperación Offline-First (`try_silent_reconnect` en `auth.rs` y `App.tsx`):** Renovación transparente de sesión al recuperar internet o despertar de suspensión sin cerrar turnos abiertos (`cash_sessions`) ni interrumpir la operación en caja.

### Cambiado
- **Ocultación Automática de Barra de Plan para Licencias Pagas (`LicenseBanner.tsx`):** La barra superior de versión y licencia ahora se muestra únicamente cuando la terminal opera bajo el plan `FREE`, ocultándose automáticamente en planes `PRO` y `ENTERPRISE` tras sincronizar el estado con el ERP.
- **Política Offline-First Permisiva por Defecto (`0033_permissive_offline_stock_policy.sql` y `migrations.rs`):** Actualización de `offline_stock_policy` a `'permissive'` para garantizar que intermitencias de red nunca bloqueen el cobro de productos con bajas existencias (`<= 2` unidades).

### Corregido
- **Desbloqueo de Venta Cuando Queda 1 Unidad en Existencia (`verify_and_reserve_stock` en `sync.rs` y `SalesStationPage.tsx`):**
  - **Validación Local Prioritaria y Respeto a Ajustes Pendientes:** Verificación primaria contra el stock físico de SQLite y omisión de la consulta remota de reserva cuando el producto tiene ajustes locales pendientes de sincronizar (`needs_erp_upload = 1`), carece de `erp_id` o tiene movimientos en la cola `sync_queue`.
  - **Eliminación de Sobrescritura Destructiva a Cero (`stock = 0`):** Corrección del fallo donde respuestas de desincronización del ERP (`PRODUCTO_NO_EXISTE` o `SIN_BODEGA`) ponían en `0` la última unidad local del producto en SQLite. Ahora solo se bloquea remotamente si existe una reserva activa real en otra caja (`RESERVADO_OTRA_CAJA`).
  - **Identificadores Completos en Verificación de Reserva:** Envío de `erpProductId`, `sku` y `barcode` en el payload de reserva y preservación del impuesto nominal fijo (`taxFixedCents`) al ajustar cantidades en caja.

---

## [0.1.14] - 2026-11-02

### Agregado
- **Conmutador Manual de Precio de Mayoreo por Línea (`SalesStationPage.tsx`):**
  - **Atajo Rápido de Teclado `F9` (o `Alt+M`):** Permite alternar instantáneamente entre precio menudeo y precio de mayoreo en el producto actualmente seleccionado o en el último artículo escaneado.
  - **Botón Conmutador en Barra de Acciones Rápidas:** Botón dedicado `[F9] Mayoreo / Mayoreo ON` que se activa dinámicamente cuando el producto seleccionado cuenta con tarifa mayorista (`wholesalePriceCents > 0`).
  - **Insignia e Interacción Directa en el Ticket:** Cada fila de producto con precio mayoreo disponible despliega una píldora interactiva `[Mayoreo: $X.XX]` o una insignia destacada `[📦 Mayoreo]` con el precio anterior tachado, permitiendo conmutar tarifas con un solo clic.
  - **Recálculo Automático y Trazabilidad:** Al conmutar a mayoreo, el subtotal, impuestos proporcionales e importe total se recalculan en tiempo real, persistiendo el valor en la venta y enviándolo intacto a la impresora y al outbox de sincronización con el ERP.
- **Rediseño Ergonómico de la Ventana de Cobro (`CobroModal.tsx`):**
  - **Medios de Pago 100% Dinámicos:** Conexión completa con el catálogo sincronizado desde el ERP (`payment_methods`), soportando métodos nativos (Efectivo, Tarjetas, Crédito Clientes, Nequi, Daviplata, Bancos) y nuevos métodos personalizados.
  - **Navegación con Flechas de Teclado `[←] [→] [↑] [↓]`:** Desplazamiento fluido entre opciones de pago sin prefijos ni atajos saturados `[F1]` a `[F8]`.
  - **Integración de "Pago Mixto" en la Cuadrícula:** Eliminación del botón flotante en cabecera y unificación como opción interactiva dentro del panel de métodos.
  - **Impresión de Ticket Opcional con Persistencia:** Toggle selector ergonómico `🖨️ Ticket: Sí / No` con atajo `Ctrl+P` y memoria local para permitir cobrar ventas rápidas sin imprimir papel cuando el cliente no lo solicita.
  - **Gestión Inteligente de Tickets en Espera (`SalesStationPage.tsx`):** Al cerrar una venta, el POS verifica si todos los tickets restantes tienen productos cargados; si es así, abre y activa automáticamente un nuevo ticket limpio para atender al siguiente cliente en fila sin bloquear la caja.
- **Purga Atómica y Transaccional de Base de Datos Local (`purge_all_local_business_data` en `auth.rs`):** Eliminación completa en orden inverso de claves foráneas de todas las tablas de negocio SQLite (`sale_return_items`, `sale_returns`, `customer_payments`, `payments`, `sale_items`, `sales`, `inventory_movements`, `product_components`, `product_tags`, `products`, `categories`, `customers`, `sync_queue`, `user_permission_audit`, `cash_sessions`, `users`, `payment_methods`, `pos_profiles`) al desvincular u olvidar la caja.
- **Restablecimiento Limpio de Fábrica (`reset_terminal_settings`):** Reseteo integral de identificadores, tokens de terminal, credenciales y establecimiento del dominio oficial `https://metahabi.com` por defecto.
- **Prueba Unitaria de Verificación de Purga:** Inclusión de `test_purge_all_local_business_data_and_reset_settings` asegurando 100% de aislamiento y tablas limpias en memoria.

### Cambiado
- **Cabecera y Separación Visual en Ventana de Cobro:** Eliminación de los badges `[F12]` y `[F10]`, remoción de la barra superior de cliente y transformación de los totales a una cinta informativa continua (*Total a Pagar | Dinero Recibido | Cambio*) con divisores verticales para que no se confundan con botones.
- **Manejo Contextual de Crédito de Clientes:** Si se selecciona Crédito Comercial, se despliega una tarjeta dedicada que valida el cupo y titular de cartera de forma inmediata.
- **Flujo Ergonómico de Desvinculación en Configuración F7 (`SettingsPage.tsx`):** Actualización del botón a *"Restablecer de Fábrica"* con modal de advertencia clara sobre la limpieza total de datos locales para traslado seguro de sucursal.
- **Inicialización de Servidor Central en Pantalla de Emparejamiento (`PairingScreen.tsx`):** Configuración de `https://metahabi.com` como URL base por defecto y placeholder amigable.

### Corregido
- **Apertura Automática del Cajón Monedero al Cobrar (`printers.rs` y `SalesStationPage.tsx`):**
  - **Sincronización de Parámetros de Hardware:** Unificación de las claves `drawer_open_on_print` y `drawer_open_on_sale` en Rust con lectura tolerante y valor por defecto activo (`true`), eliminando la discrepancia donde SQLite interpretaba falsamente que el cajón estaba deshabilitado.
  - **Apertura sin Dependencia de Impresión Física:** Invocación automática del pulso de apertura directo (`test_open_drawer`) cuando la venta incluye pagos en efectivo o devolución de cambio, garantizando que el cajón se abra de inmediato incluso si el cajero desactiva la impresión de ticket (`Ticket: No`) o si la impresora se queda sin papel.
- **Navegación Fluida con Flechas 2D en Medios de Pago (`CobroModal.tsx`):**
  - **Resolución de Clausura Estancada (Stale Closure):** Sincronización inmediata mediante referencias reactivas (`availableMethodsRef`, `selectedMethodCodeRef`, `isSplitModeRef`, `handleSubmitRef`) que erradica el bloqueo donde la selección se quedaba quieta o fija en la segunda opción.
  - **Matriz de Coordenadas 2D Bidireccional (`[←] [→] [↑] [↓]`):** Cálculo geométrico en tiempo real según el número exacto de columnas de la cuadrícula (`getComputedStyle`), permitiendo que `ArrowDown` y `ArrowUp` se desplacen verticalmente entre filas y que `ArrowLeft` y `ArrowRight` naveguen horizontalmente respetando el orden natural de lectura.
  - **Supresión de Incremento Numérico Nativo HTML5:** Intercepción con `preventDefault()` y `stopPropagation()` en el input de importe entregado (`type="number"`), impidiendo que presionar flechas arriba/abajo altere los números del monto mientras se cambia de medio de pago.
- **Erradicación de Ventas Duplicadas en el Historial del POS (Blindaje Anti-Replay en 3 Capas):**
  - **Capa 1 (Detención de Doble Evento Enter en `CobroModal.tsx`):** Corrección del problema de propagación de eventos donde presionar `Enter` en el input de monto o referencia disparaba `handleSubmit()` localmente y además burbujeaba hacia el listener global de ventana (`window.addEventListener("keydown")`), invocando la confirmación de la venta dos veces en el mismo ciclo de eventos. Se añadieron `e.preventDefault()` y `e.stopPropagation()` tanto en inputs simples como en modo mixto.
  - **Capa 2 (Bloqueo Síncrono por Referencias en Frontend):** Implementación de `isSubmittingRef` en `CobroModal.tsx` y de `isProcessingSaleRef` en `SalesStationPage.tsx`. Dado que el estado `loading` de React es asíncrono y se procesa por lotes, las referencias síncronas bloquean de inmediato cualquier segunda invocación accidental mientras la transacción está en curso.
  - **Capa 3 (Idempotencia Transaccional y Clave de Transacción en SQLite - Migración 0032):** Creación de la migración `0032_sales_client_tx_id.sql` con columna `client_tx_id` e índice único condicional `idx_sales_client_tx_id`. Si por alguna causa externa llega una solicitud duplicada con el mismo identificador, el motor de SQLite y la lógica de `sales.rs` retornan de inmediato el recibo ya generado sin crear un nuevo folio, sin registrar pagos duplicados y sin descontar doble stock de los productos.
  - **Prueba Unitaria de Idempotencia:** Adición de `test_duplicate_sale_replay_prevention` en `sales.rs` garantizando que múltiples llamadas con el mismo `client_tx_id` retornan el mismo ID de venta sin registrar dobles filas ni descontar stock adicional.
- **Blindaje Multi-Tenant en Cambio de Dominios / Empresas (`pair_terminal_code`, `pair_terminal_login` y `reconnect_terminal`):** Detección automática de cambio de `erp_url`, `empresa_id` o `caja_id` que ejecuta la purga de fábrica previa, erradicando el problema donde productos y ventas de `cmegalider.com` persistían en la terminal al conectarse a `https://metahabi.com`.
- **Eliminación de Carritos y Tickets Huérfanos en Frontend:** Vaciado estricto de `localStorage` (`pos_active_tickets`, `pos_selected_customer`, `pos_active_ticket_id`) y disparo de `pos:reset-tickets` para no dejar artículos del negocio anterior en la estación de ventas.

### Seguridad
- **Aislamiento Cero-Contaminación:** Protección contra fugas de datos de clientes (`customers`), historial de créditos y movimientos de kardex entre diferentes empresas o entornos.

---
## [0.1.13] - 2026-11-01
### Agregado
- Sincronizacion bidireccional completa POS-ERP, remocion de limite de 2000 productos y soporte para stock inicial en 0

### Cambios recientes
- feat(sync): sincronizacion bidireccional total, remocion de limite 2000 y soporte de productos stock 0
- chore: actualizar Cargo.lock para v0.1.12
---
## [0.1.12] - 2026-11-01
### Agregado
- Optimizacion de sincronizacion ERP con miles de productos, paginacion fluida y entradas directas de stock

### Cambios recientes
- feat(inventory): optimizacion de sincronizacion ERP, paginacion y flujo simplificado de entradas de stock
---
## [0.1.11] - 2026-10-31
### Agregado
- Depuracion de barra superior de login y bloqueo estricto de apagado con turno abierto
---
## [0.1.10] - 2026-10-29
### Agregado
- Sincronizacion de imagenes POS-ERP y proteccion de catalogos

### Cambios recientes
- fix(sync): corregir lectura de erp_url y despachar subida y descarga de imágenes en catálogo
---
## [0.1.9] - 2026-10-27

### Agregado
- **Rebranding Oficial a Metahabi POS:** Actualización integral de identidad visual, nombre de aplicación, banners de licencia, encabezados y documentación a Metahabi POS, preservando el almacenamiento local para total compatibilidad y continuidad operacional.
- **Botones Ergonómicos de Incremento y Reducción Unitaria en Mostrador (`SalesStationPage.tsx` y `VariosModal.tsx`):** Controles dedicados `−` y `+` por línea en la tabla del ticket de venta y en el diálogo de artículos varios para modificar la cantidad en saltos exactos de 1 unidad con prevención de apertura accidental por doble clic.

### Corregido
- **Blindaje contra Incremento Accidental de Múltiples Unidades (`VariosModal.tsx` y `SalesStationPage.tsx`):** Reemplazo de los inputs nativos con spinners de Chromium/WebView2 por campos de texto numérico controlado con sanitización estricta, eliminando el error donde la rueda del ratón o el evento repetitivo de flechas sumaba múltiples unidades por clic (ej. 29 unidades involuntarias).
- **Aislamiento de Atajos de Teclado `+` / `−` en Estación de Venta:** Adición de `stopPropagation` en la tecla `+` y `−` dentro del campo de código de barras para erradicar la doble ejecución con el listener global del teclado.
- **Generación de Claves Únicas de Línea en Artículos Varios:** Inclusión de sufijo pseudoaleatorio en el identificador de línea para prevenir colisiones de claves en React al agregar múltiples productos varios de forma continua.

---

## [0.1.8] - 2026-10-27

### Agregado
- **Impresión Térmica Nativa del Comprobante Z de Cierre de Caja (`print_shift_ticket` en `printers.rs` y `shifts.rs`):** Generación directa ESC/POS (`CP437`/`CP850`) de la tirilla de cierre y arqueo de turno con datos de empresa, terminal, folio, cajero, apertura/cierre en hora local, arqueo detallado de efectivo en gaveta (`Base Inicial`, `Ventas Efectivo`, `Abonos Efectivo`, `Devoluciones Efectivo`, `Efectivo Esperado`, `Contado Físico` y `Diferencia`), desglose de ventas por medio de pago, observaciones y líneas de firma de entrega/recepción.
- **Indicador Discreto y Automático de Sincronización (`SalesStationPage.tsx`):** Sustitución del cartel de estado por un punto luminoso minimalista (`🟢` Al día, `🔵` Sincronizando en segundo plano, `🟠` Offline) sin texto fijo, que despliega suavemente su descripción al pasar el cursor (`hover`) y sincroniza bajo demanda con un clic.
- **Despacho Automático de Cierres de Turno (`cash_session`) y Saneamiento Dead-Letter (`sync.rs`):** Sincronización automática en segundo plano de sesiones de caja cerradas hacia `/api/pos/v1/sync/cierre-turno` y transición automática a estado `failed` tras 10 intentos o errores permanentes de validación para evitar colas estancadas en `Pendiente`.

### Cambiado
- **Ergonomía de Barra Superior y Pie de Cobro (`SalesStationPage.tsx`):** Apilamiento vertical limpio de `Terminal:` y `Bodega:` (`whitespace-nowrap`) para evitar recortes de nombres largos, y reubicación del botón de reimpresión rápida junto al visor `TOTAL A PAGAR` con etiqueta compacta (`🖨️ Ticket Alt+R`).
- **Ajuste Responsivo de Ventanas Modales (`CustomerModal.tsx`, `CloseShiftModal.tsx`, `CobroModal.tsx` y `ModalRoot.tsx`):** Estructura flexible (`max-h-[92vh] flex flex-col overflow-hidden`) con cuerpo desplazable (`flex-1 min-h-0 overflow-y-auto`) y barra inferior de botones siempre fija (`shrink-0`) para garantizar visibilidad completa en cualquier resolución de pantalla.

### Corregido
- **Corrección de Impresión en Cierre de Turno (`CloseShiftModal.tsx`):** Reemplazo de la llamada a `testPrintTicket()` por `api.printers.printShiftTicket(closedShift.id)` al cerrar caja con la opción *"Imprimir comprobante Z"* activa, e inclusión del chip visual `(-) Devoluciones en efectivo` en el arqueo de turno.

---

## [0.1.7] - 2026-10-26

### Agregado
- **Codificador Nativo ESC/POS Español (`encode_escpos_text` en `printers.rs`):** Traducción directa de caracteres UTF-8 a página de códigos térmica de 1 byte (`CP437` / `CP850`) junto con desactivación de modo multibyte (`FS .`), eliminando símbolos corruptos en tildes, eñes y signos de apertura (`Cigarrería`, `Bogotá`, `¡Gracias!`).
- **Auto-Reparación Idempotente de Esquema SQLite (`ensure_critical_schema` en `migrations.rs`):** Verificación automática en cada arranque que garantiza la existencia de columnas críticas y triggers válidos sin importar la versión previa de la base de datos local.
- **Actualizador Visible en Pantalla de Bloqueo y Emparejamiento:** Montaje global de `UpdateNotificationBanner` en `App.tsx` y botón directo de búsqueda/aplicación de actualizaciones con versión dinámica real en el pie de página de `CashierLockScreen.tsx`.

### Corregido
- **Desbloqueo de Sincronización de Usuarios e Inicio de Sesión (`0029_fix_user_permission_audit_trigger.sql`):** Adición de la columna `last_modified_by` en `users` y recreación del trigger `trg_user_permissions_audit` (`WHEN OLD.permissions IS NOT NEW.permissions`), corrigiendo el error `no such column: NEW.last_modified_by` al sincronizar operadores o validar PIN contra el ERP.
- **Alineación, Tipografía y Hora Local en Impresión de Tickets (`printers.rs` y `sales.rs`):** Formato de encabezado y línea `TOTAL:` en negrita + doble altura (`ESC ! 0x18`) para evitar saltos de línea por doble ancho, conversión de fecha de venta a hora local (`datetime(s.created_at, 'localtime')`) y visualización del monto entregado (`paid_cents`) junto con el cambio.

---

## [0.1.6] - 2026-10-26

### Agregado
- **Importación y Exportación Nativa de Productos Excel (`.xlsx` Compatible con Eleventa):** Motor de procesamiento en Rust (`excel_io.rs`) y asistente interactivo de 3 pasos (`ProductImportExportModal.tsx`) con previsualización inteligente, detección de productos nuevos vs actualizaciones, creación automática de Departamentos/Categorías y exportación completa del inventario.
- **Soporte de Precio Mayoreo e Inventario Máximo (`0027_eleventa_fields.sql`):** Incorporación de los campos `wholesale_price_cents` y `max_stock` en base de datos local, modelos de dominio y formulario de catálogo.
- **Sincronización Masiva por Lotes con el ERP:** Subida automática de productos importados en bloques de 50 registros hacia el ERP, preservando los departamentos locales y evitando ciclos innecesarios en productos con existencia `0`.
- **Batería de 17 Pruebas Automatizadas de Integridad Financiera e Inventario (`cargo test`):** Cobertura integral para ventas con IVA/Impoconsumo, cambio en efectivo, pagos mixtos, combos/kits con stock compartido, límites de crédito, devoluciones (`restock` vs `merma`), arqueos de turno (Corte Z), Kardex y abonos a cartera.

### Cambiado
- **Ajuste Responsivo Integral de Estación de Ventas (`Zero-Cutoff`):** Reestructuración de contenedores principales (`flex-1 min-h-0` y `shrink-0`) en `App.tsx`, `SalesStationPage.tsx`, `ProductsPage.tsx` y `SettingsPage.tsx` para descontar dinámicamente la altura del banner superior de licencia y garantizar que el pie de página (`TOTAL A PAGAR` y botón `F12 COBRAR`) sea 100% visible en cualquier resolución de pantalla.

### Corregido
- **Cuadre Exacto de Efectivo Neto y Cambio en Gaveta (`0028_sales_paid_and_change_cents.sql`):** Cuando el cliente paga en efectivo con un billete mayor al total de la venta, `payments` almacena ahora el efectivo neto retenido en el cajón mientras `sales` conserva `paid_cents` y `change_cents` para la tirilla térmica, eliminando faltantes falsos en el arqueo de caja.
- **Totales Exactos en Ventas con Pago Mixto (`shifts.rs`):** Desacoplamiento de las consultas SQL de cabecera de ventas y desglose de medios de pago para evitar que ventas con 2 o más métodos dupliquen `total_sales_cents` en el cierre de turno.
- **Resolución de Medios de Pago y Tope de Abonos en Cartera (`customers.rs`):** Resolución automática de `payment_method_id` por código o ID interno (evitando errores `FOREIGN KEY constraint failed`), bloqueo de abonos que superen la deuda actual del cliente y preservación de devoluciones offline pendientes durante la sincronización de catálogo.

---

## [0.1.5] - 2026-10-20
### Agregado
- Actualización y optimizaciones del sistema.

### Cambios recientes
- fix(license): fix Send trait and import paths for license validation and UI
- Add license validation, UI banner, migrations, and tests
---
## [0.1.4] - 2026-10-19

### Agregado
- **Matriz Directa de Cobro Mixto (Split Ledger — Cero Pasos Extra):** Rediseño en 2 columnas que permite ingresar directamente montos por medio de pago (Efectivo, Tarjetas, Nequi, Daviplata, etc.) sin botón intermedio de "+ Añadir", con botón inteligente `+ Asignar Resto` y panel de balance en tiempo real con cálculo automático de vuelto.
- **Navegación y Selección de Productos con Flechas de Teclado (`↑` / `↓`):** Desplazamiento intuitivo por la tabla de ventas directamente desde el campo de lectura de código de barras o la estación, con auto-scroll suave para mantener visible el ítem enfocado.
- **Control Manual de Tamaño de Fuente en Píxeles (`px`):** Ajuste fino del tamaño de letra mediante botones de paso (`—` y `+` de 0.5px), input numérico directo (10px a 24px) y botones rápidos de píxeles (`12px`, `13px`, `14px`, `15.5px`, `17px`) con vista previa en vivo.
- **Pantalla de Bloqueo en Modo Claro (Eleventa Modern):** Rediseño estético con fondo claro suave (`#f8fafc`), tarjeta blanca con bordes nítidos y botón para alternar instantáneamente entre Modo Claro y Modo Oscuro.

### Cambiado
- **Supresión de Zoom/Escalado Global Forzado:** Eliminación del bloque de escalado de interfaz para garantizar renderizado nativo 100% nítido en cualquier monitor sin distorsión de tipografías ni desalineación de elementos.

---

## [0.1.3] - 2026-10-18

### Agregado
- **Matriz Directa de Cobro Mixto (Split Ledger — Cero Pasos Extra):** Rediseño integral del modal de pago mixto en 2 columnas; inputs directos de monto y referencia por método, botón inteligente `+ Asignar Resto` y panel lateral con balance en tiempo real (total, asignado, faltante y vuelto).
- **Navegación y Selección de Productos con Flechas de Teclado (`↑` / `↓`):** Desplazamiento fluido entre filas del ticket de venta directamente desde la barra del lector o cualquier área, con auto-scroll vertical para mantener enfocado el producto activo.
- **Control Manual de Tamaño de Fuente en Píxeles (`px`):** Ajuste milimétrico con botones de paso (`—` y `+` de 0.5px), input numérico libre (10px a 24px) y accesos rápidos en píxeles (`12px`, `13px`, `14px`, `15.5px`, `17px`) con vista previa en tiempo real.
- **Pantalla de Bloqueo en Modo Claro (Eleventa Modern):** Rediseño visual luminoso con tarjetas de operadores suaves, keypad nítido y selector dinámico de tema Claro/Oscuro en la barra superior.
- **Adaptabilidad Multi-Resolución Zero-Scroll:** Optimización responsiva para monitores desde 1024×768 (legacy/touch) hasta 1080p y 4K con ajuste de dimensiones mínimas de ventana (`minWidth: 960`, `minHeight: 600`), garantizando que la estación de cobro nunca genere desbordamiento vertical exterior.
- **Tabla de Ventas Líquida con Micro-Densidad:** Columnas secundarias (IVA y Existencias) adaptables que se integran como micro-etiquetas inteligentes en pantallas compactas sin sacrificar el área de descripción del producto ni el visor del total.
- **Apertura de Cajón Monedero vía Impresora (RJ11):** Integración completa del pulso eléctrico ESC/POS (Pin 2 y Pin 5) para abrir automáticamente la gaveta de dinero conectada a la parte posterior de la impresora térmica en ventas en efectivo, al imprimir tickets o con el nuevo atajo `F8` / botón en pantalla.
- **Configuración Completa de Impresora POS:** Nuevo modal `PrinterConfigModal` para detección automática de impresoras instaladas en Windows, selección de modelo térmico, pruebas de impresión y apertura de cajón monedero (pulso RJ11).
- **Impresión Térmica Directa ESC/POS:** Comando nativo en Rust (`print_sale_ticket`) que transmite los bytes directamente al spooler de la impresora sin abrir el cuadro de diálogo del navegador ni requerir confirmación manual.
- **Impresión Automática al Cobrar:** Opción de auto-impresión silenciosa inmediata tras confirmar cada venta en la estación de cobro.
- **Formateo Estricto para Tickets y PDF:** Corrección de estilos `@media print` fijando el ancho de página a 58mm u 80mm continuo, eliminando cabeceras de navegador y evitando hojas tamaño carta o A4 vacías.
- **Instalación de Actualizaciones 100% Silenciosa (`installMode: "silent"`):** Las nuevas versiones se descargan e instalan completamente en segundo plano sin desplegar ventanas nativas ni diálogos de Windows Installer (`msiexec`).
- **Reconexión Inteligente de Terminales:** Soporte en POS y ERP (`/api/pos/v1/terminal/reconectar`) para recuperar la vinculación de una caja tras desvinculaciones sin perder la configuración local.
- **Acceso Discreto de Soporte Técnico:** Enlace sutil en la pantalla de bloqueo para inicio de sesión de soporte y `SUPERADMINSAAS` mediante modal dedicado, evitando exponer usuarios administrativos a cajeros regulares.
- **Visualización de Productos Ampliada:** Ajuste de ergonomía en la lista de ítems de venta con soporte para imágenes de mayor tamaño y mejor nitidez.
- **Control de Cuota POS en ERP:** Verificación estricta de terminales permitidas según el plan (`POS_FREE` limitado a 1 terminal) con limpieza transaccional de reservas huérfanas al eliminar.

### Cambiado
- **Aislamiento Estricto de Usuarios en Bloqueo:** La pantalla de bloqueo ahora filtra y muestra únicamente los operadores y cajeros pertenecientes a la empresa activa.
- **Identidad Corporativa en Binarios:** Declaración oficial del publicador `Krouhub` y copyright en `tauri.conf.json` y `Cargo.toml`.

### Corregido
- Eliminación de la impresión a página completa (A4/Carta) y superposición de texto en descripciones y precios.
- Eliminación definitiva del diálogo gris de Windows Installer (*"Preparando la instalación..."*) durante el proceso de actualización del sistema.
- Prevención de desvinculaciones automáticas accidentales en `validate_terminal_session` causadas por interrupciones temporales de red o respuestas no autorizadas recuperables.

---

## [0.1.2] - 2026-10-17

### Agregado
- **Instalador Corporativo en Español (`es-ES`):** Banners y pantallas laterales personalizadas para instaladores WiX (`.msi`) y NSIS (`.exe`) con identidad de marca Metahabi.
- **Splash Screen Nativo en Modo Oscuro:** Configuración de fondo nativo (`backgroundColor: "#020617"`) en Tauri para eliminar el parpadeo blanco al iniciar la aplicación.
- **Recuperación de PIN en Pantalla de Bloqueo:** Flujo interactivo para restablecer credenciales locales cuando el cajero u operador olvida su clave.
- **Acceso Administrativo a Configuración (`F7`):** Acceso irrestricto garantizado a administradores de empresa para gestión de terminal.

### Cambiado
- Comprobación inmediata de actualizaciones al iniciar el sistema con notificación sutil de progreso y confirmación de *"Sistema al día"*.

---

## [0.1.1] - 2026-10-17

### Agregado
- **Rediseño Enterprise de Cierre de Caja y Arqueo:** Interfaz inspirada en Stitch con desglose dinámico de medios de pago y cálculo instantáneo de diferencias.
- **Purga de Tickets Abiertos:** Cancelación y limpieza obligatoria de tickets en curso al consolidar el arqueo de caja.
- **Protocolo de Cierre Forzoso:** Salvaguarda de turnos ante apagado del equipo, bloqueo prolongado o desconexión física.
- Soporte completo para modo oscuro y barras de desplazamiento estilizadas en formularios de turno.

### Corregido
- Eliminación de registros duplicados de saldos a crédito en el arqueo de caja.

---

## [0.1.0] - 2026-10-13

### Agregado
- **Lanzamiento Inicial de Metahabi POS.**
- **Arquitectura Offline-First:** Persistencia atómica local en SQLite embebido (`rusqlite`) con sincronización asíncrona mediante cola Outbox (`sync_queue`).
- **Estación de Ventas de Alta Velocidad:** Operación 100% mediante atajos de teclado (`F1`-`F12`, `+`, `-`, `Enter`, `Esc`) e interceptor global de lector de código de barras.
- **Integridad Financiera:** Moneda procesada estrictamente en centavos enteros (`i64`) e impuestos calculados en puntos base (BP) e impuestos fijos por unidad.
- **Control de Turnos de Caja (`cash_sessions`):** Apertura obligatoria con base de efectivo y arqueo ciego al cierre.
- **Vinculación Segura M2M:** Emparejamiento de terminales mediante código de 6 caracteres y tokens criptográficos Bearer.
