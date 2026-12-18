with used_history as (
    select
        r.avatar_product_key,
        item.product_key as item_product_key,
        nullif(r.avatar_prefab_guid, '') as used_avatar_prefab_guid,
        nullif(item.prefab_guid, '') as used_item_prefab_guid,
        r.selection_id,
        r.saved_at_ns,
        u.state in ('upload_confirmed_cau', 'upload_confirmed_manual') as upload_confirmed,
        list_contains([nullif(x.fit_mode, '') is not null for x in r.items], true) as has_item_modes,
        coalesce(nullif(lower(trim(case when has_item_modes then item.fit_mode else r.fit_mode end)), ''), 'native') as used_fit_mode,
        case when has_item_modes then item.source_character else r.source_character end as source_character,
        case when has_item_modes then item.target_character else r.target_character end as target_character,
        case when has_item_modes then item.profile_id else r.profile_id end as profile_id
    from {{ ref('stg_local__requests') }} r
    join {{ ref('mart_uploads') }} u using (selection_id),
         unnest(r.items) as t(item)
    where u.state in ('cau_registered', 'upload_confirmed_cau', 'upload_confirmed_manual', 'upload_review_required')
),
used_pairs as (
    select avatar_product_key, item_product_key, used_avatar_prefab_guid, used_item_prefab_guid, used_fit_mode,
        case when used_fit_mode = 'mochifitter' then nullif(trim(source_character), '') end as used_source_character,
        case when used_fit_mode = 'mochifitter' then nullif(trim(target_character), '') end as used_target_character,
        case when used_fit_mode = 'mochifitter' then nullif(trim(profile_id), '') end as used_profile_id,
        case when upload_confirmed then '過去にアップロード確認済み'
             else '過去に改変済み・アップロード未確認'
        end as used_evidence
    from used_history
    qualify row_number() over (
        partition by avatar_product_key, item_product_key
        order by upload_confirmed desc, saved_at_ns desc nulls last, selection_id desc,
            used_item_prefab_guid, used_fit_mode, source_character, target_character, profile_id
    ) = 1
),
owned_products as (
    select distinct product_id
    from {{ ref('mart_products') }}
    where saved is true and nullif(trim(coalesce(product_id, '')), '') is not null
),
mochifitter_core_owned as (
    select count(*) > 0 as core_owned
    from {{ ref('stg_booth__products') }} p
    cross join unnest(coalesce(p.packages, [])) as package_row(pkg)
    cross join unnest(coalesce(package_row.pkg.assets, [])) as asset_row(asset)
    where p.saved is true
      and lower(coalesce(asset_row.asset.path, '')) like 'assets/outfitretargetingsystem/%outfitretargetingsystem.dll'
),
local_asset_files as materialized (
    select distinct lower(asset_path) as asset_path_low
    from {{ ref('stg_local__assets') }}
    where source_scope = 'assets'
      and starts_with(lower(asset_path), 'assets/outfitretargetingsystem/editor/')
      and ends_with(lower(asset_path), '.json')
),
local_configs as materialized (
    select
        lower(config_kind) as config_kind,
        source_char_key,
        target_char_key
    from {{ ref('stg_local__mochifitter_configs') }}
    where is_temp is not true
),
avatar_names as materialized (
    select
        product_id,
        slug,
        name_en,
        name_ja,
        nullif(regexp_replace(lower(coalesce(nullif(slug, ''), nullif(name_en, ''), name_ja, '')), '[^a-z0-9]+', '', 'g'), '') as char_key
    from {{ ref('stg_vrcatalogue__avatars') }}
),
local_avatars as materialized (
    select product_key, product_id
    from {{ ref('mart_products') }}
    where starts_with(product_key, 'local:') and saved is true and selection_role = 'avatar'
),
local_item_prefabs as materialized (
    select
        i.product_key,
        i.product_id,
        pkg.source as item_package_source,
        pkg.sha256 as item_package_sha256,
        prefab.guid as item_prefab_guid,
        prefab.path as item_prefab_path
    from {{ ref('mart_products') }} i
    cross join unnest(i.packages) as t(pkg)
    cross join unnest(pkg.prefabs) as f(prefab)
    where starts_with(i.product_key, 'local:') and i.saved is true
      and i.selection_role in ('clothing', 'hair', 'accessory', 'item')
      and pkg.inspection_error is null
      and coalesce(prefab.prefab_role, 'unknown') <> 'utility'
),
profile_best as (
    select
        mp.*,
        (mp.download_product_id is not null and op.product_id is not null) as is_owned_profile,
        coalesce(
            nullif(
                case
                    when mp.avatar_name like '%椎名%' then 'shiina'
                    when mp.avatar_name like '%狐雨%' then 'kosame'
                    when mp.avatar_name like '%しなの%' then 'shinano'
                    when mp.avatar_name like '%桔梗%' then 'kikyo'
                    when mp.avatar_name like '%マヌカ%' then 'manuka'
                    when mp.avatar_name like '%ミルティナ%' then 'milltina'
                    when mp.avatar_name like '%セレスティア%' then 'selestia'
                    when mp.avatar_name like '%イナバ%' then 'inaba'
                    when mp.avatar_name like '%セレナート%' then 'cereate'
                    when mp.avatar_name like '%ポチ%' then 'pochi'
                    when mp.avatar_name like '%ハオラン%' then 'haolan'
                    when mp.avatar_name like '%ユリウス%' then 'julius'
                    when mp.avatar_name like '%アオイ%' then 'aoi'
                    when mp.avatar_name like '%ルルム%' then 'lulum'
                    else ''
                end,
                ''
            ),
            nullif(mp.avatar_name_key, ''),
            av.char_key,
            nullif(regexp_replace(lower(coalesce(av.slug, av.name_en, mp.avatar_name, '')), '[^a-z0-9]+', '', 'g'), ''),
            lower(trim(regexp_replace(coalesce(mp.avatar_name, ''), '\s+', '', 'g'))),
            mp.profile_id
        ) as derived_char_key
    from {{ ref('stg_mochifitter__profiles') }} mp
    left join owned_products op on op.product_id = mp.download_product_id
    left join avatar_names av on av.product_id = mp.avatar_product_id
),
profile_enriched as materialized (
    select
        p.*,
        (
            p.is_owned_profile
            or exists (
                select 1 from local_asset_files la
                where la.asset_path_low like '%config_' || p.derived_char_key || '%2template.json'
            )
            or exists (
                select 1 from local_configs lc
                where lc.config_kind = 'to_template' and lc.source_char_key = p.derived_char_key
            )
        ) as has_local_reverse,
        (
            p.is_owned_profile
            or exists (
                select 1 from local_asset_files la
                where la.asset_path_low like '%config_template%' || p.derived_char_key || '.json'
            )
            or exists (
                select 1 from local_configs lc
                where lc.config_kind = 'from_template' and lc.target_char_key = p.derived_char_key
            )
        ) as has_local_forward
    from profile_best p
),
reverse_profiles as materialized (
    select *
    from profile_enriched
    where reverse is true
    qualify row_number() over (
        partition by avatar_product_id, derived_char_key
        order by is_owned_profile desc, has_local_reverse desc, free desc, official desc, profile_id
    ) = 1
),
forward_profiles as materialized (
    select *
    from profile_enriched
    where forward is true
    qualify row_number() over (
        partition by avatar_product_id, derived_char_key
        order by is_owned_profile desc, has_local_forward desc, free desc, official desc, profile_id
    ) = 1
),
listed as (
    select a.product_key as avatar_product_key,
        i.product_key as item_product_key,
        c.relation_scope,
        case when used.item_product_key is not null then 'prior_upload_verified' else c.evidence_type end as evidence_type,
        case
            when used.item_product_key is not null then '商品記載あり・' || used.used_evidence
            when c.evidence_type = 'verified_listing_match' then 'VRCatalogue公開データ: 商品掲載との一致確認（Unity適用未確認）'
            when c.evidence_type = 'public_knowledge_note' then '公開知見ノート: 商品ID単位の参考対応（Prefab適用未実証）'
            else c.evidence_type || '（公開参考・Prefab適用未実証）'
        end as evidence,
        c.evidence_source,
        c.source_record_url,
        c.source_revision,
        c.outfit_listing_url,
        c.avatar_listing_url,
        i.item_package_source,
        i.item_package_sha256,
        i.item_prefab_guid,
        i.item_prefab_path,
        (used.item_product_key is not null) as used_before,
        used.used_avatar_prefab_guid as avatar_prefab_guid,
        case when used.item_product_key is not null then 'confirmed' else 'unconfirmed' end as applicability,
        case when used.item_product_key is not null then 'confirmed' else 'listed' end as compatibility_tier,
        case when used.item_product_key is not null then '適合確定' else '商品記載' end as compatibility_label,
        coalesce(used.used_fit_mode, 'native') as fit_mode,
        used.used_source_character as source_character,
        used.used_target_character as target_character,
        used.used_profile_id as profile_id,
        cast(null as varchar) as source_avatar_product_id,
        cast(null as varchar) as source_profile_id,
        cast(null as varchar) as target_profile_id,
        cast(null as boolean) as source_profile_owned,
        cast(null as boolean) as target_profile_owned,
        cast(null as boolean) as source_profile_free,
        cast(null as boolean) as target_profile_free,
        cast(null as boolean) as mochifitter_profiles_owned
    from {{ ref('mart_product_compatibility') }} c
    join local_avatars a on a.product_id = c.avatar_product_id
    join local_item_prefabs i on i.product_id = c.outfit_product_id
    left join used_pairs used
      on used.avatar_product_key = a.product_key and used.item_product_key = i.product_key
     and (used.used_item_prefab_guid is null or lower(i.item_prefab_guid) = lower(used.used_item_prefab_guid))
    where a.product_key <> i.product_key
),
direct_pairs as materialized (
    select distinct avatar_product_key, item_product_key from listed
),
used_unlisted as (
    select a.product_key as avatar_product_key,
        i.product_key as item_product_key,
        'local_request' as relation_scope,
        'prior_upload_verified' as evidence_type,
        used.used_evidence as evidence,
        'local_history' as evidence_source,
        cast(null as varchar) as source_record_url,
        cast(null as varchar) as source_revision,
        case when regexp_matches(coalesce(i.product_id, ''), '^[0-9]+$') then 'https://booth.pm/ja/items/' || i.product_id end as outfit_listing_url,
        case when regexp_matches(coalesce(a.product_id, ''), '^[0-9]+$') then 'https://booth.pm/ja/items/' || a.product_id end as avatar_listing_url,
        pkg.source as item_package_source,
        pkg.sha256 as item_package_sha256,
        prefab.guid as item_prefab_guid,
        prefab.path as item_prefab_path,
        true as used_before,
        used.used_avatar_prefab_guid as avatar_prefab_guid,
        'confirmed' as applicability,
        'confirmed' as compatibility_tier,
        '適合確定' as compatibility_label,
        used.used_fit_mode as fit_mode,
        used.used_source_character as source_character,
        used.used_target_character as target_character,
        used.used_profile_id as profile_id,
        cast(null as varchar) as source_avatar_product_id,
        cast(null as varchar) as source_profile_id,
        cast(null as varchar) as target_profile_id,
        cast(null as boolean) as source_profile_owned,
        cast(null as boolean) as target_profile_owned,
        cast(null as boolean) as source_profile_free,
        cast(null as boolean) as target_profile_free,
        cast(null as boolean) as mochifitter_profiles_owned
    from used_pairs used
    join {{ ref('mart_products') }} a on a.product_key = used.avatar_product_key
    join {{ ref('mart_products') }} i on i.product_key = used.item_product_key
    cross join unnest(i.packages) as t(pkg)
    cross join unnest(pkg.prefabs) as f(prefab)
    where not exists (
        select 1 from direct_pairs dp
        where dp.avatar_product_key = used.avatar_product_key
          and dp.item_product_key = used.item_product_key
    )
      and pkg.inspection_error is null
      and coalesce(prefab.prefab_role, 'unknown') <> 'utility'
      and (used.used_item_prefab_guid is null or lower(prefab.guid) = lower(used.used_item_prefab_guid))
),
core_flag as (
    select coalesce((select core_owned from mochifitter_core_owned), false) as core_owned
),
convertible_product_pairs as materialized (
    select
        dst.product_key as avatar_product_key,
        dst.product_id as avatar_product_id,
        i.product_key as item_product_key,
        i.product_id as item_product_id,
        src_c.avatar_product_id as source_avatar_product_id,
        src_mp.profile_id as source_profile_id,
        dst_mp.profile_id as target_profile_id,
        src_mp.derived_char_key as source_character,
        dst_mp.derived_char_key as target_character,
        src_mp.has_local_reverse as source_profile_owned,
        dst_mp.has_local_forward as target_profile_owned,
        src_mp.free as source_profile_free,
        dst_mp.free as target_profile_free,
        dst_mp.source as source_record_url,
        'MochiFitter変換可能 (' || coalesce(nullif(src_av.name_ja, ''), src_mp.avatar_name, src_mp.derived_char_key) ||
        ' → ' || coalesce(nullif(dst_av.name_ja, ''), dst_mp.avatar_name, dst_mp.derived_char_key) ||
        ', Profile #' || src_mp.profile_id || '→#' || dst_mp.profile_id || ')' as evidence
    from local_avatars dst
    join forward_profiles dst_mp on dst_mp.avatar_product_id = dst.product_id
    left join avatar_names dst_av on dst_av.product_id = dst.product_id
    cross join (select distinct product_key, product_id from local_item_prefabs) i
    join {{ ref('mart_product_compatibility') }} src_c on src_c.outfit_product_id = i.product_id
    join reverse_profiles src_mp on src_mp.avatar_product_id = src_c.avatar_product_id
    left join avatar_names src_av on src_av.product_id = src_c.avatar_product_id
    where dst.product_key <> i.product_key
      and src_c.avatar_product_id <> dst.product_id
      and not exists (
          select 1 from direct_pairs dp
          where dp.avatar_product_key = dst.product_key
            and dp.item_product_key = i.product_key
      )
      and not exists (
          select 1 from used_pairs up
          where up.avatar_product_key = dst.product_key
            and up.item_product_key = i.product_key
      )
    qualify row_number() over (
        partition by dst.product_key, dst_mp.derived_char_key, src_mp.derived_char_key, i.product_key
        order by
            (src_mp.is_owned_profile and dst_mp.is_owned_profile) desc,
            src_mp.is_owned_profile desc,
            (src_mp.free and dst_mp.free) desc,
            src_mp.official desc,
            src_mp.profile_id
    ) = 1
),
convertible_item_prefabs as materialized (
    select *
    from local_item_prefabs
    qualify row_number() over (
        partition by product_key, item_package_sha256, item_prefab_guid
        order by item_package_source, item_prefab_path
    ) = 1
),
convertible_candidates as (
    select
        cp.avatar_product_key,
        cp.item_product_key,
        'mochifitter_cross_avatar' as relation_scope,
        'mochifitter_profile_pair' as evidence_type,
        cp.evidence,
        'mochifitter_list' as evidence_source,
        cp.source_record_url,
        cast(null as varchar) as source_revision,
        case when regexp_matches(coalesce(cp.item_product_id, ''), '^[0-9]+$') then 'https://booth.pm/ja/items/' || cp.item_product_id end as outfit_listing_url,
        case when regexp_matches(coalesce(cp.avatar_product_id, ''), '^[0-9]+$') then 'https://booth.pm/ja/items/' || cp.avatar_product_id end as avatar_listing_url,
        ip.item_package_source,
        ip.item_package_sha256,
        ip.item_prefab_guid,
        ip.item_prefab_path,
        false as used_before,
        cast(null as varchar) as avatar_prefab_guid,
        'mochifitter_convertible' as applicability,
        'convertible' as compatibility_tier,
        '変換可能' as compatibility_label,
        'mochifitter' as fit_mode,
        cp.source_character,
        cp.target_character,
        cp.source_profile_id || '->' || cp.target_profile_id as profile_id,
        cp.source_avatar_product_id,
        cp.source_profile_id,
        cp.target_profile_id,
        cp.source_profile_owned,
        cp.target_profile_owned,
        cp.source_profile_free,
        cp.target_profile_free,
        (cf.core_owned and cp.source_profile_owned and cp.target_profile_owned) as mochifitter_profiles_owned
    from convertible_product_pairs cp
    join convertible_item_prefabs ip on ip.product_key = cp.item_product_key
    cross join core_flag cf
)
select * from listed
union all
select * from used_unlisted
union all
select * from convertible_candidates
