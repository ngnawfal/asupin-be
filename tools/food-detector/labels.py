"""Visual prompt catalog for all Indonesian food `yolo_label` entries in `seed/food_items.csv`,
plus negative/background prompts to reject non-food images."""

FOOD_PROMPTS: dict[str, list[str]] = {
    "nasi_putih": [
        "a photo of steamed white rice nasi putih on a plate",
        "a scoop of plain cooked white rice",
    ],
    "ayam_goreng": [
        "a photo of Indonesian golden fried chicken ayam goreng",
        "a piece of crispy brown fried chicken leg or breast",
    ],
    "ayam_bakar": [
        "a photo of Indonesian sweet soy grilled chicken ayam bakar",
        "charred dark brown grilled chicken piece",
    ],
    "ayam_geprek": [
        "a photo of Indonesian smashed crispy fried chicken topped with red chili sambal ayam geprek",
        "crispy fried chicken covered in crushed red chili paste",
    ],
    "ayam_rica_rica": [
        "a photo of Indonesian spicy red chili chicken stew ayam rica-rica",
        "chicken cooked in thick spicy red chili sauce",
    ],
    "semur_daging": [
        "a photo of Indonesian dark brown sweet soy braised beef semur daging",
        "beef stew pieces in dark brown gravy",
    ],
    "tempe_goreng": [
        "a photo of Indonesian golden fried tempeh slices tempe goreng",
        "sliced fried fermented soybean cake tempeh",
    ],
    "tempe_bacem": [
        "a photo of dark brown sweet braised tempeh tempe bacem",
        "caramelized dark brown Indonesian tempeh",
    ],
    "orek_tempe": [
        "a photo of Indonesian diced sweet soy stir-fried tempeh orek tempe",
        "small chopped brown tempeh pieces in sweet soy sauce",
    ],
    "tahu_goreng": [
        "a photo of golden brown fried tofu cubes tahu goreng",
        "deep fried square Indonesian tofu",
    ],
    "telur_dadar": [
        "a photo of Indonesian crispy golden fried egg omelet telur dadar",
        "flat folded fried omelet egg on a plate",
    ],
    "telur_ceplok": [
        "a photo of sunny side up fried egg telur ceplok with yellow yolk",
        "fried egg with white edges and round yolk",
    ],
    "telur_balado": [
        "a photo of whole boiled egg coated in bright red chili sauce telur balado",
        "Indonesian spicy red chili egg balado",
    ],
    "telur_rebus": [
        "a photo of peeled hard boiled egg telur rebus",
        "sliced or whole white boiled egg",
    ],
    "ikan_lele_goreng": [
        "a photo of whole crispy fried catfish ikan lele goreng",
        "long fried catfish on a plate",
    ],
    "ikan_nila_goreng": [
        "a photo of whole crispy fried tilapia fish ikan nila goreng",
        "flat whole fried freshwater fish",
    ],
    "udang_goreng": [
        "a photo of crispy battered fried shrimp prawns udang goreng tepung",
        "golden fried shrimp",
    ],
    "cumi_goreng": [
        "a photo of crispy battered fried squid calamari rings cumi goreng tepung",
        "golden fried calamari rings",
    ],
    "tumis_kangkung": [
        "a photo of Indonesian stir-fried green water spinach vegetables tumis kangkung",
        "cooked dark green leafy spinach stems",
    ],
    "tumis_buncis": [
        "a photo of stir-fried sliced green beans tumis buncis",
        "cooked green string beans vegetable dish",
    ],
    "terong_balado": [
        "a photo of fried purple eggplant in red chili sauce terong balado",
        "spicy Indonesian eggplant dish",
    ],
    "sayur_asem": [
        "a photo of Indonesian sour vegetable soup sayur asem with corn and peanuts in a bowl",
        "clear tamarind vegetable soup",
    ],
    "sayur_lodeh": [
        "a photo of Indonesian vegetables cooked in pale yellowish coconut milk soup sayur lodeh",
        "creamy coconut vegetable curry soup",
    ],
    "sayur_rebus": [
        "a photo of fresh raw sliced cucumber cabbage and green lettuce lalapan",
        "boiled or fresh green side vegetables",
    ],
    "sambal_terasi": [
        "a photo of Indonesian red chili shrimp paste sambal terasi",
        "a small scoop of red chili sauce sambal",
    ],
    "sambal_bawang": [
        "a photo of coarse red chili and garlic in oil sambal bawang",
        "spicy chopped red chili oil condiment",
    ],
    "sambal_pecel": [
        "a photo of thick brown Indonesian peanut sauce sambal pecel",
        "peanut sauce dressing over vegetables",
    ],
    "kacang_tanah": [
        "a photo of roasted or fried peanuts kacang tanah goreng",
        "shelled fried peanuts",
    ],
    "perkedel": [
        "a photo of Indonesian round fried potato patty perkedel kentang",
        "golden brown potato croquette patty",
    ],
    "bakwan": [
        "a photo of Indonesian crispy fried vegetable fritter bakwan goreng",
        "crunchy flat battered vegetable fritter",
    ],
    "pisang_goreng": [
        "a photo of Indonesian golden crispy battered fried banana pisang goreng",
        "deep fried banana fritter snack",
    ],
    "kerupuk": [
        "a photo of Indonesian white wavy crispy prawn crackers kerupuk putih",
        "round white puffy fried cracker",
    ],
    "kuah_soto": [
        "a photo of Indonesian yellow chicken soup soto ayam in a bowl",
        "soto ayam yellow broth soup with shredded chicken noodles and egg",
        "yellow turmeric soup in a bowl",
    ],
    "bakso": [
        "a photo of Indonesian meatball soup bakso in a bowl",
        "bowl of beef meatballs with noodles in clear broth",
    ],
    "mie_instan": [
        "a photo of cooked Indonesian instant noodles mie goreng or mie rebus",
        "curly yellow cooked noodles on a plate or bowl",
    ],
    "bihun_goreng": [
        "a photo of Indonesian stir-fried thin white rice vermicelli noodles bihun goreng",
        "thin fried rice noodles with vegetables",
    ],
    "hati_ayam": [
        "a photo of cooked Indonesian spiced chicken liver hati ayam",
        "dark braised or fried chicken liver pieces",
    ],
    "usus_ayam": [
        "a photo of crispy fried chicken intestines or skewers usus ayam goreng",
        "Indonesian sate usus chicken intestine",
    ],
    "es_teh_manis": [
        "a photo of a glass of iced brown sweet tea with ice cubes es teh manis",
        "cold amber iced tea drink in a glass",
    ],
    "teh_tawar": [
        "a photo of a glass or cup of plain hot tea teh tawar",
        "warm tea drink in a clear glass or mug",
    ],
    "jeruk_hangat": [
        "a photo of a glass of fresh orange juice drink jeruk hangat",
        "yellow orange citrus drink in a glass",
    ],
    "roti_tawar": [
        "a photo of sliced white sandwich bread roti tawar",
        "square slices of soft white bread",
    ],
    "pisang": [
        "a photo of fresh yellow banana fruit pisang",
        "ripe yellow bananas",
    ],
}

NEGATIVE_PROMPTS: list[str] = [
    "a photo of a person face portrait or selfie",
    "a computer screen mobile app screenshot or text document",
    "an empty wooden table desk or room interior without food",
    "a building street road car or outdoor scenery",
    "a solid blank color or abstract pattern with no food",
    "an empty plate bowl or utensils without any food",
]
