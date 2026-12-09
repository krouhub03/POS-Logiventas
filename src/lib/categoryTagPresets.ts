/**
 * Presets de respaldo para etiquetas sugeridas por categoría y subcategoría.
 * Se usan únicamente como fallback cuando la categoría aún no tiene `suggestedTags`
 * sincronizadas desde el ERP o configuradas manualmente en Taxonomía.
 */
const DEFAULT_CATEGORY_SUGGESTED_TAGS: Record<string, string> = {
  // 1. Licores y Cervezas
  "licores y cervezas": "Frío, Botella, Media, Lata, Sixpack, Garrafa, Estuche, Promo",
  "aguardiente": "Sin Azúcar, Tradicional, Tapa Azul, Tapa Roja, Tapa Verde, Tetra, Garrafa",
  "cervezas nacionales": "Lata, Botella, Retornable, Sixpack, Canasta, Light, Club, Artesanal",
  "cervezas importadas": "Lata, Botella, Sixpack, Rubia, Negra, Artesanal, Sin Alcohol",
  "cremas y aperitivos": "Crema de Whisky, Aperitivo, Dulce, Coctel, Listo para Tomar, Sin Alcohol",
  "licores importados": "Ginebra, Brandy, Coñac, Mezcal, Licor de Hierbas, Premium, Estuche",
  "licores nacionales": "Brandy, Ginebra, Anís, Crema, Aperitivo, Tradicional",
  "otros licores": "Coctel, Ready to Drink, Mezclador, Hielo, Miniatura, Sangría",
  "ron": "Añejo, Extra Añejo, Blanco, Dorado, Viejo, Tetra, Garrafa",
  "tequila": "Blanco, Reposado, Añejo, Gold, 100% Agave, Shot",
  "vinos": "Tinto, Blanco, Rosado, Espumoso, Dulce, Semiseco, Tetra, Chileno",
  "vino seco": "Tinto Seco, Blanco Seco, Cabernet, Merlot, Malbec, Reserva",
  "vodka": "Clásico, Saborizado, Cítrico, Frutos Rojos, Premium, Importado",
  "whisky": "Escocés, Bourbon, Single Malt, 12 Años, 18 Años, Miniatura, Estuche",

  // 2. Bebidas
  "bebidas": "Fría, Personal, Familiar, Sin Azúcar, Retornable, Pack",
  "aromaticas e infusiones": "Manzanilla, Hierbabuena, Frutos Rojos, Té Verde, Té Negro, Caja, Sobre",
  "gaseosas": "Personal, 400ml, 1.5L, 2.5L, 3L, Lata, Cero Azúcar, Retornable",
  "jugos y aguas": "Agua Natural, Agua con Gas, Agua Saborizada, Jugo Cajita, Néctar, Té Helado, Energizante, Hidratante",

  // 3. Cigarrillos
  "cigarrillos": "Mentolado, Cápsula, Rojo, Azul, Suave, Largo",
  "cajetillas": "Cajetilla x20, Cajetilla x10, Doble Cápsula, Mentolado, Clásico, Vape / Pod",
  "cigarrillos por unidad": "Unidad, Mentolado, Cápsula, Clásico, Encendedor",

  // 4. Dulcería y Snacks
  "dulceria y snacks": "Individual, Familiar, Lonchera, Display, Promo, Sin Azúcar",
  "chocolates importados": "Barra, Bombones, Avellana, Blanco, Amargo, Estuche Regalo, Relleno",
  "chocolates nacionales": "Barra, Chocolate de Mesa, Choco-Maní, Wafer, Monedas, Relleno",
  "dulceria": "Gomitas, Chicles, Mentas, Chupetas, Caramelos, Arequipe, Bocadillo, Malvaviscos",
  "galletas": "Saladas, Dulces, Rellenas, Wafer, Integrales, Con Chips, Taco, Lonchera",
  "paquetes y snacks": "Papas, Platanitos, Maíz / Nachos, Maní, Mixto, Chicharrón, Picante, Familiar",

  // 5. Despensa y Mercado
  "despensa y mercado": "Canasta Básica, Económico, Familiar, Granel, Fresco, Refrigerado",
  "alimentos de primera necesidad": "Arroz, Aceite, Azúcar, Sal, Granos, Pasta, Harina, Café, Chocolate, Huevos, Salsas",
  "embutidos": "Salchicha, Jamón, Mortadela, Chorizo, Salchichón, Tocineta, Refrigerado",
  "enlatados": "Atún, Sardinas, Maíz Tierno, Arveja, Frijol, Salchicha Lata, Frutas en Almíbar",
  "lacteos": "Leche Entera, Deslactosada, Yogur, Kumis, Queso, Mantequilla, Crema de Leche, Avena",
  "panaderia": "Alfajor, Ponqué, Torta, Pan Tajado, Tostadas, Pan Dulce, Integral, Sin Azúcar",

  // 6. Aseo y Hogar
  "aseo y hogar": "Hogar, Familiar, Repuesto, Económico, Multiusos",
  "aseo hogar": "Detergente, Suavizante, Blanqueador, Lavaloza, Desinfectante, Jabón Barra, Esponja, Bolsas Basura",
  "aseo personal": "Jabón Baño, Shampoo, Crema Dental, Cepillo, Desodorante, Papel Higiénico, Toallas Higiénicas, Pañales, Cuchillas",
  "desechables": "Vasos, Platos, Cubiertos, Servilletas, Pitillos, Aluminio, Vinipel, Portacomidas",

  // 7. Mascotas
  "mascotas": "Perro, Gato, Cachorro, Adulto, Granel",
  "aseo mascotas": "Arena Gato, Shampoo Mascota, Bolsas Recogedoras, Antipulgas, Pañitos",
  "comida para mascotas": "Concentrado Perro, Concentrado Gato, Alimento Húmedo, Sobre, Snacks Mascota, Granel",

  // 8. Medicamentos
  "medicamentos": "Analgésico, Antigripal, Digestivo, Vitaminas, Suero Oral, Primeros Auxilios, Curitas, Sobre, Blíster",

  // 9. Otros
  "otros": "Pilas, Encendedores, Papelería, Cargadores, Preservativos, Hielo, Regalos, Varios",
};

function normalizeCategoryKey(name: string): string {
  return name
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .trim()
    .toLowerCase()
    .replace(/\s+/g, " ");
}

export function getFallbackSuggestedTags(categoryName?: string | null): string {
  if (!categoryName) return "";
  return DEFAULT_CATEGORY_SUGGESTED_TAGS[normalizeCategoryKey(categoryName)] ?? "";
}
