{{ config(materialized='table') }}

with avatar_names as (
    select
        product_id,
        nullif(regexp_replace(lower(coalesce(nullif(slug, ''), nullif(name_en, ''), name_ja, '')), '[^a-z0-9]+', '', 'g'), '') as dict_char_key
    from {{ ref('stg_vrcatalogue__avatars') }}
),
avatar_prefabs as (
    select
        ap.product_key as avatar_product_key,
        ap.product_id as avatar_product_id,
        coalesce(nullif(ap.product_name, ''), ap.product_key) as avatar_name,
        ap.prefab_guid,
        ap.prefab_path,
        ap.is_mod_base_variant,
        coalesce(
            nullif(
                case
                    when regexp_matches(lower(ap.prefab_path), '(^|[^a-z0-9])inaba([^a-z0-9]|$)') then 'inaba'
                    when regexp_matches(lower(ap.prefab_path), '(^|[^a-z0-9])shiina([^a-z0-9]|$)') then 'shiina'
                    when regexp_matches(lower(ap.prefab_path), '(^|[^a-z0-9])kosame([^a-z0-9]|$)') then 'kosame'
                    when regexp_matches(lower(ap.prefab_path), '(^|[^a-z0-9])milltina([^a-z0-9]|$)') then 'milltina'
                    when regexp_matches(lower(ap.prefab_path), '(^|[^a-z0-9])selestia([^a-z0-9]|$)') then 'selestia'
                    when regexp_matches(lower(ap.prefab_path), '(^|[^a-z0-9])julius([^a-z0-9]|$)') then 'julius'
                    when regexp_matches(lower(ap.prefab_path), '(^|[^a-z0-9])haolan([^a-z0-9]|$)') then 'haolan'
                    when regexp_matches(lower(ap.prefab_path), '(^|[^a-z0-9])pochi([^a-z0-9]|$)') then 'pochi'
                    when regexp_matches(lower(ap.prefab_path), '(^|[^a-z0-9])aoi([^a-z0-9]|$)') then 'aoi'
                    when regexp_matches(lower(ap.prefab_path), '(^|[^a-z0-9])kanae([^a-z0-9]|$)') then 'kanae'
                    when regexp_matches(lower(ap.prefab_path), '(^|[^a-z0-9])cereate([^a-z0-9]|$)') then 'cereate'
                    when regexp_matches(lower(ap.prefab_path), '(^|[^a-z0-9])lulum([^a-z0-9]|$)') then 'lulum'
                    when regexp_matches(lower(ap.prefab_path), '(^|[^a-z0-9])shinano([^a-z0-9]|$)') then 'shinano'
                    when regexp_matches(lower(ap.prefab_path), '(^|[^a-z0-9])kikyo([^a-z0-9]|$)') then 'kikyo'
                    when regexp_matches(lower(ap.prefab_path), '(^|[^a-z0-9])manuka([^a-z0-9]|$)') then 'manuka'
                    else ''
                end,
                ''
            ),
            an.dict_char_key,
            nullif(regexp_replace(lower(coalesce(ap.product_name, '')), '[^a-z0-9]+', '', 'g'), ''),
            ''
        ) as char_key,
        ap.renderer_nodes
    from {{ ref('mart_avatar_prefabs') }} ap
    left join avatar_names an on an.product_id = ap.product_id
    where ap.source_kind = 'package'
      and ap.saved is true
      and (ap.prefab_role = 'avatar' or ap.has_avatar_descriptor)
      and coalesce(ap.prefab_role, 'unknown') <> 'utility'
    qualify row_number() over (
        partition by lower(ap.prefab_guid)
        order by ap.inspected desc, len(coalesce(ap.renderer_nodes, [])) desc, ap.is_mod_base_variant desc, ap.package_sha256
    ) = 1
),
nodes_unnested as (
    select
        p.avatar_product_key,
        p.avatar_product_id,
        p.avatar_name,
        p.prefab_guid,
        p.prefab_path,
        p.is_mod_base_variant,
        p.char_key,
        n.path,
        n.name,
        n.renderer_type,
        n.active,
        coalesce(len(n.material_names), 0) as material_count,
        lower(regexp_replace(coalesce(n.path, '') || ' ' || coalesce(n.name, ''), '([a-z])([A-Z])', '\1 \2', 'g')) as camel_text
    from avatar_prefabs p,
         unnest(p.renderer_nodes) as t(n)
),
classified_nodes as (
    select
        avatar_product_key,
        avatar_product_id,
        avatar_name,
        prefab_guid,
        prefab_path,
        is_mod_base_variant,
        char_key,
        path,
        name,
        renderer_type,
        active,
        material_count,
        case
            when renderer_type in ('ParticleSystemRenderer', 'TrailRenderer', 'LineRenderer')
              or regexp_matches(camel_text, '(^|[^a-z0-9])(helper|gizmo|collider|proxy|anchor|dummy|shadow|particle|fx)([^a-z0-9]|$)')
                then 'helper'
            when regexp_matches(camel_text, '(^|[^a-z0-9])(bra|brassiere|panties|panty|under|underwear|inner|bikini|swimsuit|swimwear|lingerie|camisole)([^a-z0-9]|$)|brassiere|下着|ブラ|パンツ')
                then 'underwear'
            when regexp_matches(camel_text, '(^|[^a-z0-9])(cloth|clothes|clothing|costume|dress|wear|outerwear|outfit|shirt|blouse|top|tops|skirt|pants|buggypants|hakama|trousers|shorts|jacket|coat|hoodie|parka|cardigan|bolero|sweater|onepiece|pajama|pajamas|uniform|sailor|blazer|vest|petticoat|kimono|yukata|maid|overalls|corset)([^a-z0-9]|$)|outerwear|buggypants|衣装|服|スカート|シャツ|制服|袴')
                then 'clothing'
            when regexp_matches(camel_text, '(^|[^a-z0-9])(shoe|shoes|boot|boots|sandal|sandals|heel|heels|sock|socks|sox|stocking|stockings|tights|garter|legwarmer|leggings)([^a-z0-9]|$)|sneakers|靴下|靴|ブーツ')
                then 'footwear'
            when (
                regexp_matches(camel_text, '(^|[^a-z0-9])(ribbon|bow|bowtie|hat|cap|beret|crown|hairpin|hairband|headband|headwear|clip|earring|glasses|goggle|goggles|bag|pouch|belt|strap|choker|collar|tie|necktie|necklace|bracelet|anklet|scarf|muffler|glove|gloves|globes|armwarmer|cape|cloak|apron|frill|lace|corsage|cuff|suspenders|acc|acce|accessory|furappe|frappe|kamikazari|kazari|fukukazari)([^a-z0-9]|$)|kamikazari|fukukazari|リボン|帽子|装飾|アクセ|チョーカー|髪飾り')
                or (regexp_matches(camel_text, '(^|[^a-z0-9])(ring|flowerring)([^a-z0-9]|$)|flowerring') and strpos(camel_text, 'halo') = 0)
            )
                then 'accessory'
            when regexp_matches(camel_text, '(^|[^a-z0-9])(kemomimi|mimi|ear|ears|humanear|horn|tail|sippo|shippo|wing|wings|halo)([^a-z0-9]|$)|耳|尻尾|しっぽ')
                then 'kemono'
            when regexp_matches(camel_text, '(^|[^a-z0-9])(hair|hairs|ahoge|bang|bangs|twintail|ponytail|sidetail)([^a-z0-9]|$)|髪')
                then 'hair'
            when regexp_matches(camel_text, '(^|[^a-z0-9])(body|bodyall|skin|face|head|eye|eyes|lash|lashes|brow|brows|mouth|tongue|tooth|teeth|lip|lips|cheek|tear|sweat|blush|nail|fang)([^a-z0-9]|$)|素体|体|顔|目')
                then 'body'
            else 'other'
        end as category
    from nodes_unnested
),
with_actions as (
    select
        c.*,
        ov.avatar_prefab_guid is not null as has_override,
        coalesce(ov.strip_base_clothing, true) as strip_base_clothing,
        case when c.category in ('underwear', 'clothing', 'footwear', 'accessory') then 'strip' else 'keep' end as default_action,
        case
            when ov.remove_objects is not null and list_contains(ov.remove_objects, c.path) then 'strip'
            when ov.keep_objects is not null and list_contains(ov.keep_objects, c.path) then 'keep'
            when c.category in ('underwear', 'clothing', 'footwear', 'accessory') then 'strip'
            else 'keep'
        end as effective_action
    from classified_nodes c
    left join {{ ref('stg_local__mod_base_overrides') }} ov
      on lower(ov.avatar_prefab_guid) = lower(c.prefab_guid)
),
aggregated as (
    select
        avatar_product_key,
        prefab_guid,
        bool_or(has_override) as has_override,
        bool_and(strip_base_clothing) as strip_base_clothing,
        coalesce(list(path order by path) filter (where effective_action = 'strip' and (active or has_override)), cast([] as varchar[])) as recommended_remove_objects,
        coalesce(list(path order by path) filter (where effective_action = 'keep' and category <> 'helper'), cast([] as varchar[])) as recommended_keep_objects,
        coalesce(list(
            struct_pack(
                path := path,
                name := name,
                renderer_type := renderer_type,
                active := active,
                material_count := material_count,
                category := category,
                default_action := default_action,
                effective_action := effective_action
            )
            order by
                case default_action when 'strip' then 0 else 1 end,
                case category
                    when 'clothing' then 0
                    when 'underwear' then 1
                    when 'footwear' then 2
                    when 'accessory' then 3
                    when 'body' then 4
                    when 'hair' then 5
                    when 'kemono' then 6
                    when 'other' then 7
                    else 8
                end,
                path
        ), cast([] as struct(
            path varchar, name varchar, renderer_type varchar, active boolean,
            material_count bigint, category varchar, default_action varchar, effective_action varchar
        )[])) as nodes
    from with_actions
    group by avatar_product_key, prefab_guid
)
select
    p.avatar_product_key,
    p.avatar_product_id,
    p.avatar_name,
    p.prefab_guid,
    p.prefab_path,
    p.is_mod_base_variant,
    coalesce(ag.has_override, ov.avatar_prefab_guid is not null, false) as has_override,
    coalesce(ag.strip_base_clothing, ov.strip_base_clothing, true) as strip_base_clothing,
    p.char_key,
    coalesce(ag.recommended_remove_objects, coalesce(ov.remove_objects, cast([] as varchar[]))) as recommended_remove_objects,
    coalesce(ag.recommended_keep_objects, coalesce(ov.keep_objects, cast([] as varchar[]))) as recommended_keep_objects,
    coalesce(ag.nodes, cast([] as struct(
        path varchar, name varchar, renderer_type varchar, active boolean,
        material_count bigint, category varchar, default_action varchar, effective_action varchar
    )[])) as nodes
from avatar_prefabs p
left join aggregated ag
  on ag.avatar_product_key = p.avatar_product_key
 and lower(ag.prefab_guid) = lower(p.prefab_guid)
left join {{ ref('stg_local__mod_base_overrides') }} ov
  on lower(ov.avatar_prefab_guid) = lower(p.prefab_guid)
order by p.avatar_product_key, p.is_mod_base_variant desc, p.prefab_path
