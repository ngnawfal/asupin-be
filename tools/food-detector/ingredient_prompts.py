"""Zero-shot SigLIP2 prompts for common single ingredients and small items (vegetables, fruit, plain
protein, staples, snacks, drinks) for the Quick Food Scan.  Each label reuses an existing TKPI row of
`seed/food_items.csv` through its exact `name`; `group` joins look-alike items so the detector reports
only one of them."""

INGREDIENTS: dict[str, dict] = {
    # Leafy greens and herbs
    "pakcoy": {
        "tkpi": "Sawi putih / pecai, segar (Pak choi, fresh)",
        "group": "leafy_green",
        "prompts": [
            "a photo of fresh green pak choi bok choy with thick pale stems and smooth dark green leaves",
            "bunches of small bok choy with white spoon-shaped stalks, raw",
        ],
    },
    "sawi_hijau": {
        "tkpi": "Sawi, segar (Chinese mustard, fresh)",
        "group": "leafy_green",
        "prompts": [
            "a photo of fresh green mustard greens sawi hijau with long green stalks and wavy leaves",
            "a bunch of raw green choy sum mustard greens on a market stall",
        ],
    },
    "caisim": {
        "tkpi": "Caisin, segar (Caisin, fresh)",
        "group": "leafy_green",
        "prompts": [
            "a photo of fresh caisim choy sum with slender green stems, oval leaves and small yellow flowers",
            "a bundle of raw thin-stemmed Chinese flowering cabbage",
        ],
    },
    "bayam": {
        "tkpi": "Bayam, segar (Spinach, fresh)",
        "group": "leafy_green",
        "prompts": [
            "a photo of fresh green spinach bayam bunch with tender oval leaves and thin stems",
            "a bunch of raw bright green Indonesian spinach with pinkish roots",
        ],
    },
    "bayam_merah": {
        "tkpi": "Bayam merah, segar (Spinach, red, fresh)",
        "group": "leafy_green",
        "prompts": [
            "a photo of red amaranth bayam merah with green leaves splashed with deep magenta red centres",
            "a bunch of raw red and green spinach with purple-red stems",
        ],
    },
    "kangkung": {
        "tkpi": "Kangkung, segar (Kangkong, fresh)",
        "group": "leafy_green",
        "prompts": [
            "a photo of fresh water spinach kangkung bunch with long hollow green stems and arrow-shaped leaves",
            "a tied bundle of raw morning glory greens",
        ],
    },
    "selada": {
        "tkpi": "Selada, segar (Lettuce)",
        "group": "leafy_green",
        "prompts": [
            "a photo of fresh green lettuce selada with crinkled frilly pale green leaves",
            "a head of raw lettuce leaves, light green and crisp",
        ],
    },
    "daun_singkong": {
        "tkpi": "Daun singkong, segar (Casava, leaf, fresh)",
        "group": "leafy_green",
        "prompts": [
            "a photo of raw cassava leaves daun singkong, dark green hand-shaped leaves with long stalks",
            "a bundle of fresh palmate dark green leaves with thin reddish-green stems",
        ],
    },
    "daun_kelor": {
        "tkpi": "Daun kelor, segar (Drumstick tree, leaf, fresh)",
        "group": "herb_green",
        "prompts": [
            "a photo of fresh moringa leaves daun kelor, tiny round green leaflets on thin branches",
            "a bunch of raw drumstick tree leaves with very small oval leaflets",
        ],
    },
    "kemangi": {
        "tkpi": "Daun selasih, segar (Hoary basil, leaf, fresh)",
        "group": "herb_green",
        "prompts": [
            "a photo of fresh basil leaves kemangi, small bright green pointed leaves in a bunch",
            "a handful of raw lemon basil sprigs with thin stems, served as lalapan",
        ],
    },
    "daun_bawang": {
        "tkpi": "Daun bawang  merah, segar (Shallot, leaf, fresh)",
        "group": "herb_green",
        "prompts": [
            "a photo of fresh spring onion scallion leaves with long hollow green tubes and white bulb ends",
            "a bunch of raw green onions with white bases tied together",
        ],
    },
    "seledri": {
        "tkpi": "Seledri, segar (Celery, fresh)",
        "group": "herb_green",
        "prompts": [
            "a photo of fresh celery leaves seledri, small jagged bright green leaves on thin ribbed stalks",
            "a small bunch of raw Chinese celery with thin green stems",
        ],
    },
    "rumput_laut": {
        "tkpi": "Rumput laut (Seaweed)",
        "group": "seaweed",
        "prompts": [
            "a photo of seaweed rumput laut, dark green, brown or purple ribbons and branches of sea vegetable",
            "a pile of wet raw seaweed strands or dried black nori sheets",
        ],
    },

    # Cabbage family, sprouts and mushrooms
    "kol": {
        "tkpi": "Kool merah,kool putih (Cabbage, fresh)",
        "group": "cabbage",
        "prompts": [
            "a photo of a round white-green cabbage head kol with tightly layered pale green leaves",
            "a whole raw cabbage with veined crisp light green outer leaves",
        ],
    },
    "kembang_kol": {
        "tkpi": "Kool kembang (Cauliflower, fresh/white headed cabbage, fresh)",
        "group": "cauliflower",
        "prompts": [
            "a photo of a white cauliflower kembang kol head with dense bumpy creamy curds and green leaves",
            "a raw cauliflower floret cluster, white with a knobbly texture",
        ],
    },
    "taoge": {
        "tkpi": "Taoge, segar (Mung bean, sprout, fresh)",
        "group": "sprout",
        "prompts": [
            "a photo of fresh bean sprouts taoge, pile of thin white crunchy stems with small yellow-green heads",
            "a heap of raw mung bean sprouts, pale white and translucent",
        ],
    },
    "jamur_tiram": {
        "tkpi": "Jamur tiram, segar (Oyster mushroom)",
        "group": "mushroom",
        "prompts": [
            "a photo of fresh oyster mushrooms jamur tiram, clusters of smooth grey-white fan-shaped caps",
            "a pack of raw white to light grey oyster mushrooms with short stems",
        ],
    },
    "jamur_merang": {
        "tkpi": "Jamur merang, segar (Straw mushroom)",
        "group": "mushroom",
        "prompts": [
            "a photo of straw mushrooms jamur merang, small egg-shaped brownish-grey caps with pale stems",
            "raw straw mushrooms with dark grey-brown rounded caps and white bases",
        ],
    },
    "jamur_kuping": {
        "tkpi": "Jamur kuping, segar (fungus, earwod, fresh)",
        "group": "mushroom",
        "prompts": [
            "a photo of wood ear mushrooms jamur kuping, dark brown to black wavy ear-shaped rubbery pieces",
            "soaked black fungus with glossy, floppy, ear-like folds",
        ],
    },
    "rebung": {
        "tkpi": "Rebung, segar (Bamboo shoot, fresh)",
        "group": "bamboo_shoot",
        "prompts": [
            "a photo of bamboo shoots rebung, cone-shaped pale yellow shoots with brown overlapping husk leaves",
            "peeled raw bamboo shoot slices in pale cream colour",
        ],
    },

    # Root vegetables
    "wortel": {
        "tkpi": "Wortel, segar (Carrot, fresh)",
        "group": "root_veg",
        "prompts": [
            "a photo of fresh orange carrots wortel with tapered bodies and green leafy tops",
            "a pile of raw bright orange carrots, whole or sliced",
        ],
    },
    "lobak": {
        "tkpi": "Lobak, segar (Turnip, fresh)",
        "group": "root_veg",
        "prompts": [
            "a photo of a white radish lobak daikon, long smooth white root with green leafy top",
            "a raw large white turnip-like root, smooth and cylindrical",
        ],
    },
    "bit": {
        "tkpi": "Bit, segar (Beet, fresh)",
        "group": "root_veg",
        "prompts": [
            "a photo of red beetroot bit, round deep purple-red roots with leafy stalks",
            "a raw dark magenta beet bulb with a thin tail, sliced showing red rings",
        ],
    },
    "bengkuang": {
        "tkpi": "Bengkuang, segar (Yam bean, fresh)",
        "group": "root_veg",
        "prompts": [
            "a photo of jicama bengkuang, round flat tan-brown root with a thin papery skin and white juicy flesh",
            "a raw turnip-shaped brown yam bean, peeled and sliced showing crisp white flesh",
        ],
    },

    # Tubers
    "kentang": {
        "tkpi": "Kentang, segar (Yam, fresh)",
        "group": "tuber",
        "prompts": [
            "a photo of raw potatoes kentang, round to oval pale yellow-brown tubers with smooth thin skin",
            "a pile of whole brown potatoes with small eyes, some peeled showing pale yellow flesh",
        ],
    },
    "ubi_jalar_merah": {
        "tkpi": "Ubi jalar merah, segar (Sweet potato, redish, fresh)",
        "group": "tuber",
        "prompts": [
            "a photo of raw sweet potatoes ubi jalar, elongated reddish-brown tubers with tapered ends",
            "a heap of whole red-skinned sweet potatoes, cut one showing orange or cream flesh",
        ],
    },
    "singkong": {
        "tkpi": "Ketela pohon/ singkong, segar (Cassava, fresh)",
        "group": "tuber",
        "prompts": [
            "a photo of raw cassava singkong roots, long cylindrical rough dark brown bark with white flesh when cut",
            "peeled raw cassava chunks, white starchy flesh with a central fibre",
        ],
    },
    "talas": {
        "tkpi": "Talas bogor, segar (Taro, bogor, fresh)",
        "group": "tuber",
        "prompts": [
            "a photo of taro talas corms, round hairy brown tubers with ring-like markings",
            "raw taro roots, one cut open showing white flesh with purple speckles",
        ],
    },

    # Steamed and boiled starches
    "singkong_kukus": {
        "tkpi": "Ketela pohon/singkong kukus",
        "group": "tuber_cooked",
        "prompts": [
            "a photo of boiled steamed cassava singkong rebus, pale cream-yellow soft chunks on a plate",
            "cooked cassava pieces, white to yellowish with a fibrous core and soft crumbly look",
        ],
    },
    "ubi_kukus": {
        "tkpi": "Ubi jalar, kuning, kukus",
        "group": "tuber_cooked",
        "prompts": [
            "a photo of steamed sweet potato ubi rebus, golden yellow-orange soft pieces with some skin on",
            "boiled sweet potato chunks, moist yellow-orange flesh on a plate",
        ],
    },
    "ubi_ungu_kukus": {
        "tkpi": "Ubi jalar tinta/ kemayung kukus",
        "group": "tuber_cooked",
        "prompts": [
            "a photo of steamed purple sweet potato ubi ungu, deep violet soft flesh in chunks",
            "cooked purple yam halves with dark purple skin and vivid lilac flesh",
        ],
    },
    "talas_kukus": {
        "tkpi": "Talas bogor, kukus",
        "group": "tuber_cooked",
        "prompts": [
            "a photo of steamed taro talas kukus, pale creamy chunks with faint purple specks",
            "boiled taro pieces, off-white and starchy on a plate",
        ],
    },
    "jagung_rebus": {
        "tkpi": "Jagung muda, rebus",
        "group": "corn",
        "prompts": [
            "a photo of boiled corn on the cob jagung rebus, plump yellow kernels in rows with a steaming husk",
            "a cooked yellow sweet corn cob served hot on a plate",
        ],
    },

    # Fruit vegetables, gourds and beans
    "timun": {
        "tkpi": "Ketimun, segar (Cucumber, fresh)",
        "group": "gourd",
        "prompts": [
            "a photo of fresh cucumbers timun, long dark green smooth cylinders, sliced into pale green rings",
            "a pile of raw green cucumber with slices showing watery pale flesh and seeds",
        ],
    },
    "labu_siam": {
        "tkpi": "Labu siam, segar (Chayote, fresh)",
        "group": "gourd",
        "prompts": [
            "a photo of chayote labu siam, pale green pear-shaped vegetables with wrinkled grooves",
            "raw light green chayote squash, whole and halved showing a single flat seed",
        ],
    },
    "pare": {
        "tkpi": "Paria putih, segar (Bitter guard, fresh)",
        "group": "gourd",
        "prompts": [
            "a photo of bitter gourd pare, long green warty ridged vegetable with bumpy skin",
            "raw bitter melon sliced into rings with white pith and seeds",
        ],
    },
    "oyong": {
        "tkpi": "Gambas (oyong), segar (Angled loofah, fresh)",
        "group": "gourd",
        "prompts": [
            "a photo of angled loofah gambas oyong, long green ridged vegetable with sharp lengthwise ribs",
            "raw green ridged luffa squash, whole and sliced",
        ],
    },
    "labu_kuning": {
        "tkpi": "Labu kuning, segar (Pumpkin, fresh)",
        "group": "pumpkin",
        "prompts": [
            "a photo of pumpkin labu kuning, round ribbed orange or green squash with deep orange flesh",
            "a cut raw pumpkin showing orange flesh and seeds, or chunks of orange pumpkin",
        ],
    },
    "tomat": {
        "tkpi": "Tomat merah, segar (Tomato, red, fresh)",
        "group": "tomato",
        "prompts": [
            "a photo of fresh red tomatoes tomat, glossy round bright red fruit with green calyx",
            "a pile of ripe red tomatoes, whole and sliced showing juicy seeds",
        ],
    },
    "terong_ungu": {
        "tkpi": "Terong, segar (Eggplant, fresh)",
        "group": "eggplant",
        "prompts": [
            "a photo of purple eggplants terong, long glossy dark violet vegetables with green caps",
            "raw aubergine, shiny deep purple skin, sliced showing cream-white flesh",
        ],
    },
    "jagung_manis": {
        "tkpi": "Jagung muda, kuning, mentah (Corn,baby, yellow, raw)",
        "group": "corn",
        "prompts": [
            "a photo of raw sweet corn jagung manis, a cob wrapped in green husk with yellow kernels",
            "fresh unpeeled corn ears with green leaves and tassels at a market",
        ],
    },
    "baby_corn": {
        "tkpi": "Jagung muda / semi, segar (Baby corn, fresh)",
        "group": "corn",
        "prompts": [
            "a photo of baby corn jagung semi, tiny pale yellow cobs with tight rows of small kernels",
            "raw miniature corn spears, creamy yellow and finger-sized",
        ],
    },
    "buncis": {
        "tkpi": "Buncis, segar (Green bean, fresh)",
        "group": "long_bean",
        "prompts": [
            "a photo of green beans buncis, slender bright green straight pods in a pile",
            "fresh raw French beans, short smooth green pods with pointed tips",
        ],
    },
    "kacang_panjang": {
        "tkpi": "Kacang panjang, segar (Yard-long bean, fresh)",
        "group": "long_bean",
        "prompts": [
            "a photo of yardlong beans kacang panjang, very long thin dark green pods tied in bundles",
            "fresh raw long beans coiled in a bunch, slender and flexible",
        ],
    },
    "kacang_kapri": {
        "tkpi": "Kapri muda, segar (Pease, fresh)",
        "group": "long_bean",
        "prompts": [
            "a photo of snow peas kacang kapri, flat pale green pods with small bulges of peas",
            "raw sugar snap pea pods, bright green and flat",
        ],
    },
    "petai": {
        "tkpi": "Petai, segar (Stinky bean, fresh)",
        "group": "pod_seed",
        "prompts": [
            "a photo of stink beans petai, long flat green pods with bulging seed bumps, hanging in a bunch",
            "peeled petai seeds, large bright green almond-shaped beans",
        ],
    },
    "jengkol": {
        "tkpi": "Jengkol, segar (Dogfruit, fresh)",
        "group": "pod_seed",
        "prompts": [
            "a photo of jengkol, dark brown to maroon round flat seeds like large buttons, piled together",
            "raw dogfruit beans with glossy shell and pale yellowish inside",
        ],
    },
    "nangka_muda": {
        "tkpi": "Nangka muda, segar (Jackfruit, young, fresh)",
        "group": "unripe_fruit_veg",
        "prompts": [
            "a photo of young green jackfruit nangka muda, pale green spiky chunks with a white fibrous interior",
            "cut raw unripe jackfruit sliced into pale pieces, used for gudeg",
        ],
    },
    "jantung_pisang": {
        "tkpi": "Jantung pisang, segar (Banana, flower, fresh)",
        "group": "banana_blossom",
        "prompts": [
            "a photo of banana blossom jantung pisang, large teardrop-shaped deep purple-maroon flower bud",
            "a raw banana heart with overlapping dark red-purple petals",
        ],
    },

    # Chilies and aromatics
    "cabai_merah": {
        "tkpi": "Cabai merah, segar (Chili papper)",
        "group": "chili",
        "prompts": [
            "a photo of fresh red chilies cabai merah, long curved glossy bright red peppers",
            "a heap of raw large red chili peppers with green stems",
        ],
    },
    "cabai_rawit": {
        "tkpi": "Cabai rawit, segar (Chili papper)",
        "group": "chili",
        "prompts": [
            "a photo of bird's eye chilies cabai rawit, tiny slim red and green hot peppers piled up",
            "a handful of very small raw red and green chili peppers",
        ],
    },
    "cabai_hijau": {
        "tkpi": "Cabai hijau, segar (Chili papper)",
        "group": "chili",
        "prompts": [
            "a photo of green chilies cabai hijau, long smooth glossy green peppers",
            "a pile of raw green chili peppers with stems",
        ],
    },
    "paprika": {
        "tkpi": "Cabai gembor merah, segar (Chili papper)",
        "group": "bell_pepper",
        "prompts": [
            "a photo of red bell pepper paprika, large glossy blocky red pepper with a green stem",
            "a raw red capsicum, whole and cut showing hollow interior with seeds",
        ],
    },
    "bawang_merah": {
        "tkpi": "Bawang merah, segar (Shallot)",
        "group": "onion",
        "prompts": [
            "a photo of shallots bawang merah, small purple-red bulbs with papery skins in a pile",
            "raw small red onions, glossy reddish-purple with pointed tips",
        ],
    },
    "bawang_bombay": {
        "tkpi": "Bawang bombay, segar (Onion, fresh)",
        "group": "onion",
        "prompts": [
            "a photo of onions bawang bombay, large round golden-brown bulbs with papery skin",
            "a raw big yellow or white onion, whole and sliced into rings",
        ],
    },
    "bawang_putih": {
        "tkpi": "Bawang putih, segar (Garlic)",
        "group": "garlic",
        "prompts": [
            "a photo of garlic bawang putih, white papery bulbs divided into cloves",
            "raw garlic heads and peeled off-white cloves",
        ],
    },
    "jahe": {
        "tkpi": "Jahe, segar (Ginger, root)",
        "group": "rhizome",
        "prompts": [
            "a photo of fresh ginger jahe, knobby beige-brown rhizome with thin skin and yellow flesh",
            "raw ginger root pieces, bumpy finger-like with ringed segments",
        ],
    },
    "kunyit": {
        "tkpi": "Kunyit, segar (Turmeric)",
        "group": "rhizome",
        "prompts": [
            "a photo of fresh turmeric kunyit, orange-brown rhizome fingers that stain yellow-orange when cut",
            "raw turmeric roots, small knobby with bright orange flesh",
        ],
    },
    "lengkuas": {
        "tkpi": "Boros laja (lengkuas), segar (Rhizomes / Galanga)",
        "group": "rhizome",
        "prompts": [
            "a photo of galangal lengkuas, pale cream-pink thick rhizome with reddish rings and knobs",
            "raw large galangal root, light yellow-white with brown ring marks",
        ],
    },

    # Fruits
    "jeruk_manis": {
        "tkpi": "Jeruk manis, segar (orange, fresh)",
        "group": "citrus",
        "prompts": [
            "a photo of oranges jeruk manis, round bright orange citrus fruit with dimpled skin",
            "a pile of whole and halved oranges showing juicy segments",
        ],
    },
    "jeruk_keprok": {
        "tkpi": "Jeruk garut-keprok (Mandarin)",
        "group": "citrus",
        "prompts": [
            "a photo of mandarin oranges jeruk keprok, small flat round loose-skinned orange-yellow fruits",
            "peeled tangerines with orange segments, thin loose skin",
        ],
    },
    "jeruk_nipis": {
        "tkpi": "Jeruk nipis, segar (Lime, fresh)",
        "group": "citrus",
        "prompts": [
            "a photo of limes jeruk nipis, small round green thin-skinned citrus fruits, some halved",
            "a handful of raw green limes with juicy pale green flesh",
        ],
    },
    "jeruk_bali": {
        "tkpi": "Jeruk bali, segar (Pummelo, fresh)",
        "group": "citrus",
        "prompts": [
            "a photo of pomelo jeruk bali, very large round pale green-yellow citrus with thick rind",
            "a peeled pomelo showing big pink or white juicy segments",
        ],
    },
    "lemon": {
        "tkpi": "Lemon, segar (Lemon, fresh)",
        "group": "citrus",
        "prompts": [
            "a photo of lemons, oval bright yellow citrus fruits with pointed ends and textured skin",
            "yellow lemon slices and wedges on a table",
        ],
    },
    "apel": {
        "tkpi": "Apel, segar",
        "group": "apple_like",
        "prompts": [
            "a photo of apples apel, round red or green shiny fruit with a short stem",
            "whole and sliced fresh apples showing white flesh and core",
        ],
    },
    "kesemek": {
        "tkpi": "Kesemek, segar (Persimmons, fresh)",
        "group": "apple_like",
        "prompts": [
            "a photo of persimmons kesemek, round flat-topped orange fruit with a green leafy calyx",
            "ripe orange persimmons, smooth and glossy, whole or halved",
        ],
    },
    "jambu_biji": {
        "tkpi": "Jambu biji (Guava, fresh)",
        "group": "apple_like",
        "prompts": [
            "a photo of guavas jambu biji, round pale green fruit with smooth skin, cut one showing pink flesh and seeds",
            "fresh green guava with white or pink inside full of small seeds",
        ],
    },
    "jambu_air": {
        "tkpi": "Jambu air, segar (Roseapple, fresh)",
        "group": "apple_like",
        "prompts": [
            "a photo of water apples jambu air, bell-shaped glossy pink-red waxy fruit",
            "a pile of shiny red rose apples with a flat open bottom",
        ],
    },
    "mangga": {
        "tkpi": "Mangga, segar (Mango, fresh)",
        "group": "mango",
        "prompts": [
            "a photo of mango mangga, oval yellow-orange fruit with a green blush, cut showing bright orange flesh",
            "ripe mangoes, whole and sliced cubes on a plate",
        ],
    },
    "mangga_muda": {
        "tkpi": "Mangga muda, segar (Mango, unripe, fresh)",
        "group": "mango",
        "prompts": [
            "a photo of green unripe mango mangga muda, firm dark green oval fruit with pale yellow-green flesh",
            "sliced sour green mango served with chili salt",
        ],
    },
    "semangka": {
        "tkpi": "Semangka, segar (Water melon, fresh)",
        "group": "melon",
        "prompts": [
            "a photo of watermelon semangka, big striped green rind, red juicy flesh with black seeds in slices",
            "a wedge of bright red watermelon with a thin green rind",
        ],
    },
    "melon": {
        "tkpi": "Melon, segar",
        "group": "melon",
        "prompts": [
            "a photo of melon, round pale green or orange fruit with netted skin and sweet pale flesh",
            "slices of honeydew or cantaloupe melon in light green or orange colour",
        ],
    },
    "pepaya": {
        "tkpi": "Pepaya, segar (Papaya, fresh)",
        "group": "papaya",
        "prompts": [
            "a photo of papaya pepaya, elongated green-yellow fruit cut to show orange flesh and black seeds",
            "sliced ripe orange papaya with a hollow of shiny black seeds",
        ],
    },
    "nanas": {
        "tkpi": "Nanas, segar (Pineapple, fresh)",
        "group": "pineapple",
        "prompts": [
            "a photo of pineapple nanas, golden brown spiky-diamond skin fruit with a green leafy crown",
            "peeled pineapple chunks and rings, bright yellow juicy flesh",
        ],
    },
    "salak": {
        "tkpi": "Salak, segar (snake fruit, fresh)",
        "group": "salak",
        "prompts": [
            "a photo of snake fruit salak, small teardrop fruit with brown scaly snake-like skin",
            "a pile of peeled salak with pale yellow-white fleshy segments and brown shell",
        ],
    },
    "rambutan": {
        "tkpi": "Rambutan, segar (Rambutan)",
        "group": "rambutan",
        "prompts": [
            "a photo of rambutan, round red fruits covered in soft hairy green-tipped spines",
            "a cluster of hairy red rambutan with a peeled one showing glossy translucent white flesh",
        ],
    },
    "alpukat": {
        "tkpi": "Alpukat, segar (Avocado, fresh)",
        "group": "avocado",
        "prompts": [
            "a photo of avocado alpukat, pear-shaped dark green fruit, halved showing creamy green flesh and a large brown seed",
            "ripe avocado with rough dark skin and smooth pale green flesh",
        ],
    },
    "durian": {
        "tkpi": "Durian, segar (Durian, fresh)",
        "group": "spiky_fruit",
        "prompts": [
            "a photo of durian, large green-brown fruit covered in sharp thorny spikes, opened to show yellow custard-like pods",
            "spiky durian husk with soft yellow flesh segments inside",
        ],
    },
    "nangka": {
        "tkpi": "Nangka masak pohon, segar (Jack fruit, fresh)",
        "group": "spiky_fruit",
        "prompts": [
            "a photo of ripe jackfruit nangka, big green bumpy-skinned fruit with golden yellow fleshy bulbs inside",
            "yellow jackfruit pods stacked on a plate, sticky and fibrous",
        ],
    },
    "sirsak": {
        "tkpi": "Sirsak, segar (Soursop, fresh)",
        "group": "spiky_fruit",
        "prompts": [
            "a photo of soursop sirsak, oval green fruit with soft curved spines and creamy white pulp with black seeds",
            "a cut soursop showing white fibrous flesh and dark seeds",
        ],
    },
    "manggis": {
        "tkpi": "Manggis, segar (Mangosteen, fresh)",
        "group": "mangosteen",
        "prompts": [
            "a photo of mangosteen manggis, round deep purple fruit with a green cap, opened to show white garlic-like segments",
            "a pile of dark maroon purple mangosteens with one cut in half",
        ],
    },
    "duku": {
        "tkpi": "Duku, segar",
        "group": "langsat",
        "prompts": [
            "a photo of langsat duku, small round pale yellow-brown thin-skinned fruits in a cluster on a stem",
            "bunches of tan yellowish round fruit with translucent white segments inside",
        ],
    },
    "belimbing": {
        "tkpi": "Belimbing, segar (Starfruit, fresh)",
        "group": "starfruit",
        "prompts": [
            "a photo of starfruit belimbing, yellow-green waxy fruit with five ridges, sliced into star shapes",
            "cross-section star slices of crisp pale yellow carambola",
        ],
    },
    "buah_naga": {
        "tkpi": "Buah Naga Merah, segar",
        "group": "dragon_fruit",
        "prompts": [
            "a photo of red dragon fruit buah naga, bright magenta oval fruit with green scaly leaves, cut showing white or red flesh with black seeds",
            "sliced pitaya with vivid pink or magenta skin and speckled flesh",
        ],
    },
    "markisa": {
        "tkpi": "Markisa, segar (Giant Granadilla, fresh)",
        "group": "passion_fruit",
        "prompts": [
            "a photo of passion fruit markisa, round purple or yellow wrinkled fruit, cut open showing orange jelly pulp with black seeds",
            "halved markisa with gooey orange-yellow seeded pulp",
        ],
    },

    # Raw and plain proteins
    "tahu_putih": {
        "tkpi": "Tahu, mentah",
        "group": "tofu",
        "prompts": [
            "a photo of plain white tofu tahu putih, soft square blocks in water or on a plate",
            "cubes of raw white soft bean curd with a smooth cream colour",
        ],
    },
    "tempe_mentah": {
        "tkpi": "Tempe kedelai murni, mentah",
        "group": "tempeh",
        "prompts": [
            "a photo of raw tempeh block tempe, rectangular cake of pale soybeans bound by white mould, wrapped in banana leaf or plastic",
            "a plain slab of fermented soybean cake, off-white with visible beans",
        ],
    },
    "telur_mentah": {
        "tkpi": "Telur ayam ras, segar (Domestic chicken, egg, fresh)",
        "group": "egg_raw",
        "prompts": [
            "a photo of raw chicken eggs telur ayam, smooth ovals with brown or white shells in a tray or basket",
            "a carton of fresh brown eggs",
        ],
    },
    "telur_puyuh": {
        "tkpi": "Telur burung puyuh, segar (Quail, egg, fress)",
        "group": "quail_egg",
        "prompts": [
            "a photo of quail eggs telur puyuh, very small cream eggs with brown speckles, or peeled white boiled ones",
            "a pile of tiny speckled bird eggs",
        ],
    },
    "ikan_bandeng": {
        "tkpi": "Ikan bandeng, segar (Milkfish, raw)",
        "group": "raw_fish",
        "prompts": [
            "a photo of fresh milkfish bandeng, long silver slender whole fish with a forked tail on ice",
            "a raw silvery elongated fish with shiny scales at a market",
        ],
    },
    "ikan_tongkol": {
        "tkpi": "Ikan tongkol, segar (Tuna, fresh)",
        "group": "raw_fish",
        "prompts": [
            "a photo of fresh tuna tongkol, torpedo-shaped dark blue-grey fish with silver belly",
            "whole raw mackerel tuna with a smooth streamlined body on a stall",
        ],
    },
    "ikan_kembung": {
        "tkpi": "Ikan oci, kembung, segar (Indian mackerels, fresh)",
        "group": "raw_fish",
        "prompts": [
            "a photo of fresh mackerel kembung, small striped blue-green silvery fish piled together",
            "a heap of raw small silver mackerel with dark stripes on the back",
        ],
    },
    "ikan_mas": {
        "tkpi": "Ikan mas, segar (Common carp, fresh)",
        "group": "raw_fish",
        "prompts": [
            "a photo of fresh carp ikan mas, deep golden-brown scaly freshwater fish with whiskers",
            "a raw whole golden carp with big scales",
        ],
    },
    "ikan_mujair": {
        "tkpi": "Ikan mujahir, segar (Mozambique tilapia, fresh)",
        "group": "raw_fish",
        "prompts": [
            "a photo of fresh tilapia ikan mujair, oval grey-silver freshwater fish with a spiny dorsal fin",
            "raw whole tilapia with greenish silver scales on ice",
        ],
    },
    "ikan_patin": {
        "tkpi": "Ikan patin, segar (Striped catfish, fresh)",
        "group": "raw_fish",
        "prompts": [
            "a photo of fresh patin catfish, smooth scaleless grey-white elongated fish with barbels",
            "a raw striped catfish with a pale belly and dark back",
        ],
    },
    "ikan_kakap": {
        "tkpi": "Ikan kakap, segar",
        "group": "raw_fish",
        "prompts": [
            "a photo of fresh snapper ikan kakap, large pinkish-red or grey fish with strong scales",
            "a raw whole red snapper with orange-pink body on ice",
        ],
    },
    "ikan_teri_kering": {
        "tkpi": "Ikan teri, kering, mentah (Anchovy)",
        "group": "dried_fish",
        "prompts": [
            "a photo of dried anchovies ikan teri, tiny slender silvery-beige dried fish in a pile",
            "a heap of small dried salted baby fish with dark eyes",
        ],
    },
    "sarden_kaleng": {
        "tkpi": "Sardines dalam kaleng",
        "group": "canned_fish",
        "prompts": [
            "a photo of canned sardines, an opened tin of silver fish in red tomato sauce",
            "metal tin of sardines packed side by side in orange-red sauce",
        ],
    },
    "udang_mentah": {
        "tkpi": "Udang, segar (Shrimp, fresh)",
        "group": "shrimp",
        "prompts": [
            "a photo of raw shrimp udang, pinkish grey translucent curled crustaceans with tails and shells",
            "a pile of fresh prawns with long antennae and grey-blue shells",
        ],
    },
    "cumi_mentah": {
        "tkpi": "Cumi-cumi, segar (Squid, fresh)",
        "group": "squid",
        "prompts": [
            "a photo of raw squid cumi-cumi, whole translucent pale-pink bodies with fins and tentacles",
            "fresh cleaned squid tubes and tentacles in white-purple speckled skin",
        ],
    },
    "kepiting": {
        "tkpi": "Kepiting, segar (Crab, fresh)",
        "group": "crab",
        "prompts": [
            "a photo of crab kepiting, hard-shelled crustacean with big claws, brown-green or red when cooked",
            "a raw swimmer crab with a blue-green speckled shell and claws",
        ],
    },
    "kerang": {
        "tkpi": "Kerang, segar",
        "group": "shellfish",
        "prompts": [
            "a photo of clams kerang, pile of small round or oval grey-brown striped shells",
            "fresh raw mussels or cockles in dark shells in a heap",
        ],
    },
    "daging_sapi": {
        "tkpi": "Sapi, daging, lemak sedang, segar (Beef, medium fat, fresh)",
        "group": "raw_meat",
        "prompts": [
            "a photo of raw beef daging sapi, dark red lean meat chunks with white fat marbling on a tray",
            "fresh cut red meat slices at a butcher stall",
        ],
    },
    "ayam_mentah": {
        "tkpi": "Ayam, daging, segar (Chicken, meat, fresh)",
        "group": "raw_meat",
        "prompts": [
            "a photo of raw chicken pieces ayam mentah, pale pink skin-on drumsticks, wings and breast on a tray",
            "uncooked whole chicken with pale yellow-pink skin at a market",
        ],
    },
    "daging_kambing": {
        "tkpi": "Kambing, daging, segar (Goat, meat, fresh)",
        "group": "raw_meat",
        "prompts": [
            "a photo of raw goat meat daging kambing, dark reddish lean pieces on bone",
            "fresh mutton cuts with deep red meat and creamy white fat",
        ],
    },
    "daging_bebek": {
        "tkpi": "Bebek (itik), daging, segar (Duck, meat, fresh)",
        "group": "raw_meat",
        "prompts": [
            "a photo of raw duck daging bebek, whole pale yellow plucked duck with long neck",
            "uncooked duck pieces with creamy-yellow skin",
        ],
    },
    "hati_sapi": {
        "tkpi": "Sapi, liver, segar (Liver, beef, fresh)",
        "group": "raw_offal",
        "prompts": [
            "a photo of raw beef liver hati sapi, glossy dark maroon-brown slab with a smooth surface",
            "fresh sliced liver in deep reddish-brown colour",
        ],
    },
    "babat": {
        "tkpi": "Sapi, babat, segar (Tripe, fresh)",
        "group": "raw_offal",
        "prompts": [
            "a photo of beef tripe babat, cream-white or pale grey honeycomb or ridged pieces of stomach lining",
            "raw cleaned tripe with a rubbery, folded, textured look",
        ],
    },
    "sosis": {
        "tkpi": "Sapi, daging, sosis (Worst)",
        "group": "sausage",
        "prompts": [
            "a photo of sausages sosis, pinkish-brown cylinders linked or lying on a plate",
            "cooked red-brown sausage links with glossy casing",
        ],
    },
    "kornet": {
        "tkpi": "Sapi, daging, kornet",
        "group": "canned_meat",
        "prompts": [
            "a photo of corned beef kornet, pink-red minced meat block from a can with visible fat",
            "an opened tin of pink compressed corned beef",
        ],
    },
    "abon_sapi": {
        "tkpi": "Sapi, abon, asli",
        "group": "abon",
        "prompts": [
            "a photo of shredded dried meat floss abon, a pile of fluffy light brown fibrous strands",
            "a heap of golden-brown meat floss in a bowl",
        ],
    },
    "ayam_suwir": {
        "tkpi": "Ayam suwir",
        "group": "shredded_chicken",
        "prompts": [
            "a photo of shredded cooked chicken ayam suwir, fine pulled pale to brown strands in a bowl",
            "a pile of hand-torn boiled chicken meat on a plate",
        ],
    },

    # Grains, rice, noodles and staples
    "beras_mentah": {
        "tkpi": "Beras giling, mentah (Rice, raw)",
        "group": "raw_grain",
        "prompts": [
            "a photo of raw white rice beras, small hard translucent white grains in a heap or sack",
            "a scoop of uncooked white rice grains",
        ],
    },
    "beras_merah": {
        "tkpi": "Beras tumbuk merah, mentah (Rice, brown with husk, raw)",
        "group": "raw_grain",
        "prompts": [
            "a photo of raw red brown rice beras merah, dry grains in dull reddish-brown colour",
            "a bowl of uncooked reddish brown unhusked rice",
        ],
    },
    "beras_hitam": {
        "tkpi": "Beras hitam, mentah (Rice, raw)",
        "group": "raw_grain",
        "prompts": [
            "a photo of raw black rice beras hitam, dry grains in dark purple-black colour",
            "a heap of uncooked shiny black glutinous-looking rice grains",
        ],
    },
    "beras_ketan": {
        "tkpi": "Beras ketan putih tumbuk, mentah (Glutinous rice, white, husk,raw)",
        "group": "raw_grain",
        "prompts": [
            "a photo of raw white glutinous rice beras ketan, chalky opaque short white grains",
            "uncooked opaque milky white sticky rice grains in a bowl",
        ],
    },
    "kacang_hijau_kering": {
        "tkpi": "Kacang hijau, kering (Mung bean, raw)",
        "group": "dried_beans",
        "prompts": [
            "a photo of dried mung beans kacang hijau, small round olive-green glossy beans in a pile",
            "a scoop of tiny green dry beans",
        ],
    },
    "kacang_merah_kering": {
        "tkpi": "Kacang merah, kering (Kidney bean, kering)",
        "group": "dried_beans",
        "prompts": [
            "a photo of dried red kidney beans kacang merah, glossy dark red kidney-shaped beans in a pile",
            "a bowl of uncooked maroon dry beans",
        ],
    },
    "kacang_kedelai_kering": {
        "tkpi": "Kacang kedelai, kering (Soya bean, dried)",
        "group": "dried_beans",
        "prompts": [
            "a photo of dried soybeans kacang kedelai, round pale cream-yellow beans in a heap",
            "a scoop of dry beige soy beans",
        ],
    },
    "nasi_merah": {
        "tkpi": "Nasi beras merah",
        "group": "cooked_rice",
        "prompts": [
            "a photo of cooked brown rice nasi merah, fluffy reddish brown grains on a plate",
            "a scoop of steamed red-brown rice with a speckled texture",
        ],
    },
    "nasi_jagung": {
        "tkpi": "Nasi jagung",
        "group": "cooked_rice",
        "prompts": [
            "a photo of corn rice nasi jagung, pale yellow crushed corn grains cooked like rice on a plate",
            "steamed yellow cornmeal grits served as rice substitute",
        ],
    },
    "ketan_putih": {
        "tkpi": "Ketan putih, matang",
        "group": "cooked_rice",
        "prompts": [
            "a photo of cooked glutinous rice ketan putih, sticky glossy white clumped grains",
            "steamed white sticky rice in a compact mound, sometimes in banana leaf",
        ],
    },
    "ketan_hitam": {
        "tkpi": "Ketan hitam, matang",
        "group": "cooked_rice",
        "prompts": [
            "a photo of cooked black sticky rice ketan hitam, glossy dark purple-black clumped grains",
            "steamed black glutinous rice on a plate",
        ],
    },
    "mie_basah": {
        "tkpi": "Mi basah",
        "group": "noodle_yellow",
        "prompts": [
            "a photo of fresh yellow wet noodles mi basah, bundles of oily yellow wavy noodles",
            "raw yellow egg noodles in loose tangled heaps",
        ],
    },
    "mie_kuning_rebus": {
        "tkpi": "Mie kuning rebus",
        "group": "noodle_yellow",
        "prompts": [
            "a photo of boiled plain yellow noodles mie kuning rebus, glossy soft yellow strands on a plate",
            "cooked yellow wheat noodles without toppings",
        ],
    },
    "bihun": {
        "tkpi": "Bihun, mentah",
        "group": "noodle_white",
        "prompts": [
            "a photo of dry rice vermicelli bihun, thin white straight noodle bundles",
            "a block of dry white thin rice noodles tied in a pack",
        ],
    },
    "makaroni": {
        "tkpi": "Makaroni, mentah",
        "group": "pasta",
        "prompts": [
            "a photo of dry macaroni, small curved tubes of pale yellow pasta in a pile",
            "a handful of uncooked elbow macaroni",
        ],
    },
    "oatmeal": {
        "tkpi": "Oatmeal instan",
        "group": "oatmeal",
        "prompts": [
            "a photo of oatmeal, a bowl of cream-beige porridge with soft flakes",
            "a bowl of rolled oats cooked into a thick creamy porridge, sometimes with fruit toppings",
        ],
    },

    # Snacks and small items
    "emping": {
        "tkpi": "Emping (kerupuk melinjo)",
        "group": "cracker",
        "prompts": [
            "a photo of emping melinjo crackers, thin round flat translucent brown-cream chips with an uneven surface",
            "a pile of fried flat round bitter nut crisps in pale golden brown",
        ],
    },
    "keripik_kentang": {
        "tkpi": "Keripik kentang",
        "group": "chips",
        "prompts": [
            "a photo of potato chips keripik kentang, thin golden crisp slices in a bag or bowl",
            "wavy light yellow fried potato crisps piled up",
        ],
    },
    "keripik_singkong": {
        "tkpi": "Keripik singkong",
        "group": "chips",
        "prompts": [
            "a photo of cassava chips keripik singkong, thin crispy pale cream-yellow rounds or strips",
            "fried cassava crisps in a bag, light and brittle",
        ],
    },
    "keripik_tempe": {
        "tkpi": "Keripik tempe",
        "group": "chips",
        "prompts": [
            "a photo of tempeh chips keripik tempe, thin flat rectangular golden brown crisp slices with a textured pattern",
            "crispy fried tempeh sheets with tiny holes, stacked",
        ],
    },
    "keripik_ubi": {
        "tkpi": "Keripik ubi",
        "group": "chips",
        "prompts": [
            "a photo of sweet potato chips keripik ubi, thin orange-yellow crisp slices",
            "fried sweet potato crisps in orange or purple colour in a bag",
        ],
    },
    "kacang_mete": {
        "tkpi": "Kacang mete/biji jambu monyet, goreng",
        "group": "nuts",
        "prompts": [
            "a photo of roasted cashew nuts kacang mete, crescent-shaped light beige-golden nuts in a bowl",
            "a heap of kidney-shaped fried cashews",
        ],
    },
    "kacang_tanah_rebus": {
        "tkpi": "Kacang tanah rebus dg kulit",
        "group": "nuts",
        "prompts": [
            "a photo of boiled peanuts in shell kacang tanah rebus, brownish pods with wrinkled shells piled together",
            "steamed peanut pods wet and light brown",
        ],
    },
    "kacang_kedelai_rebus": {
        "tkpi": "Kacang kedelai, rebus",
        "group": "nuts",
        "prompts": [
            "a photo of boiled soybeans kacang kedelai rebus, plump pale green-yellow round beans, sometimes still in fuzzy pods",
            "cooked edamame beans in a bowl",
        ],
    },
    "kuaci": {
        "tkpi": "Kwaci",
        "group": "seeds",
        "prompts": [
            "a photo of sunflower seeds kuaci, small black and white striped or grey shells in a pile",
            "roasted flat pointed black-and-white striped seeds in a bowl",
        ],
    },
    "biskuit": {
        "tkpi": "Biskuit",
        "group": "biscuit",
        "prompts": [
            "a photo of biscuits biskuit, round or square golden brown flat dry cookies on a plate or in a pack",
            "a stack of crisp crackers or cookies with a baked golden surface",
        ],
    },
    "pastel": {
        "tkpi": "Pastel",
        "group": "pastry_fried",
        "prompts": [
            "a photo of Indonesian pastel, half-moon shaped golden fried pastry with a crimped edge",
            "crispy fried turnover filled with vegetables and vermicelli, golden brown",
        ],
    },
    "kue_sus": {
        "tkpi": "Kue sus",
        "group": "pastry_choux",
        "prompts": [
            "a photo of cream puffs kue sus, small round golden choux pastry buns, sometimes dusted with sugar",
            "baked hollow golden puff pastry balls filled with custard cream",
        ],
    },
    "cokelat_batang": {
        "tkpi": "Coklat manis, batang (Chocolate, bar)",
        "group": "chocolate",
        "prompts": [
            "a photo of a chocolate bar coklat, rectangular dark brown glossy segmented squares in foil wrapper",
            "broken pieces of dark brown chocolate with a shiny surface",
        ],
    },
    "madu": {
        "tkpi": "Madu (Honey)",
        "group": "sweetener_jar",
        "prompts": [
            "a photo of honey madu, golden amber thick syrup in a glass jar or bottle with dipper",
            "a jar of clear amber liquid honey dripping from a wooden spoon",
        ],
    },
    "gula_aren": {
        "tkpi": "Gula aren (Sugar, palm)",
        "group": "sugar_block",
        "prompts": [
            "a photo of palm sugar gula aren, brown to dark caramel-colored round discs or cylinders",
            "dark brown hard blocks of coconut palm sugar",
        ],
    },
    "gula_pasir": {
        "tkpi": "Gula putih (Sugar cane)",
        "group": "sugar_white",
        "prompts": [
            "a photo of white granulated sugar gula pasir, a pile of fine white crystals in a bowl or packet",
            "a spoon of sparkling white sugar crystals",
        ],
    },
    "kecap_manis": {
        "tkpi": "Kecap (Soyabean sauce)",
        "group": "sauce_bottle",
        "prompts": [
            "a photo of sweet soy sauce kecap manis, a bottle of thick dark black-brown sauce",
            "a plastic bottle with dark brown glossy liquid and a red label",
        ],
    },
    "saus_tomat": {
        "tkpi": "Saos tomat (Tomato, sauce)",
        "group": "sauce_bottle",
        "prompts": [
            "a photo of tomato ketchup saus tomat, a squeeze bottle of bright red thick sauce",
            "a bottle or sachet of red tomato sauce",
        ],
    },
    "selai_kacang": {
        "tkpi": "Selai kacang",
        "group": "spread",
        "prompts": [
            "a photo of peanut butter selai kacang, a jar of thick tan-brown smooth spread",
            "a jar and knife with creamy brown peanut paste",
        ],
    },

    # Dairy and drinks
    "susu_putih": {
        "tkpi": "Susu UHT",
        "group": "dairy",
        "prompts": [
            "a photo of a glass of white milk susu, opaque creamy-white liquid in a tall glass or carton",
            "a carton of UHT milk next to a glass of fresh white milk",
        ],
    },
    "susu_kental_manis": {
        "tkpi": "Susu kental manis",
        "group": "dairy",
        "prompts": [
            "a photo of sweetened condensed milk susu kental manis, a can of thick pale cream-colored syrupy milk with a blue or white label",
            "a spoon dripping thick beige-white condensed milk",
        ],
    },
    "susu_kedelai": {
        "tkpi": "Susu kedelai",
        "group": "dairy",
        "prompts": [
            "a photo of soy milk susu kedelai, a glass of pale cream-white soybean drink",
            "a bottle or cup of beige soy milk",
        ],
    },
    "yoghurt": {
        "tkpi": "Yoghurt, segar",
        "group": "dairy",
        "prompts": [
            "a photo of yoghurt, a white thick creamy dairy in a cup or bowl, sometimes with fruit",
            "a plastic cup of smooth white plain yogurt with a spoon",
        ],
    },
    "keju": {
        "tkpi": "Keju",
        "group": "cheese",
        "prompts": [
            "a photo of cheese keju, a block or slices of pale yellow-orange firm dairy",
            "sliced processed cheddar cheese, bright yellow, square",
        ],
    },
    "mentega": {
        "tkpi": "Mentega (Margarine)",
        "group": "butter",
        "prompts": [
            "a photo of butter or margarine mentega, a yellow block or tub of soft creamy spread",
            "a pat of pale yellow butter on a plate with a knife",
        ],
    },
    "kopi_hitam": {
        "tkpi": "Kopi bubuk instant (Coffee, instant)",
        "group": "coffee",
        "prompts": [
            "a photo of black coffee kopi, a cup of dark brown hot drink with foam on a saucer",
            "a mug of black Indonesian coffee with grounds",
        ],
    },
}
