with dictionary_roles as (
    select product_id, list(role order by role) as roles,
           case when count(*) = 1 then min(role) end as role
    from {{ ref('stg_vrcatalogue__items') }} group by product_id
),
listed_compatibility as (
    select outfit_product_id as product_id,
           list(avatar_product_id order by avatar_product_id) as avatar_product_ids
    from {{ ref('mart_product_compatibility') }}
    where outfit_product_id in (select product_id from {{ ref('stg_booth__products') }})
    group by outfit_product_id
),
successful as (
    select r.*
    from {{ ref('stg_local__requests') }} r
    where r.decision = 'accepted' and exists (
        select 1 from {{ ref('mart_uploads') }} u
        where u.selection_id = r.selection_id
          and u.state in ('upload_confirmed_manual', 'upload_confirmed_cau')
    )
),
prefab_enriched_by_pkg as (
    select
        p.product_key,
        pkg.source as package_source,
        pkg.sha256 as package_sha256,
        list(
            struct_pack(
                guid := pf.guid,
                path := pf.path,
                preview_png := coalesce(ap.preview_png, pf.preview_png, false),
                role_hint := pf.role_hint,
                has_mesh_hint := coalesce(pf.has_mesh_hint, false),
                has_ma_or_vf_hint := coalesce(pf.has_ma_or_vf_hint, false),
                inspected := coalesce(ap.inspected, false),
                prefab_asset_type := coalesce(ap.prefab_asset_type, ''),
                has_avatar_descriptor := coalesce(ap.has_avatar_descriptor, pf.role_hint in ('avatar', 'descriptor_candidate'), false),
                has_pipeline_manager := coalesce(ap.has_pipeline_manager, false),
                has_animator := coalesce(ap.has_animator, false),
                is_humanoid := coalesce(ap.is_humanoid, false),
                has_skinned_mesh := coalesce(ap.has_skinned_mesh, false),
                has_mesh_renderer := coalesce(ap.has_mesh_renderer, false),
                has_modular_avatar := coalesce(ap.has_modular_avatar, false),
                has_vrcfury := coalesce(ap.has_vrcfury, false),
                missing_scripts := coalesce(ap.missing_scripts, 0),
                prefab_role := coalesce(
                    ap.prefab_role,
                    case
                        when pf.role_hint in ('avatar', 'descriptor_candidate') then 'avatar'
                        when coalesce(pf.has_mesh_hint, false) or coalesce(pf.has_ma_or_vf_hint, false) then 'wearable'
                        else 'unknown'
                    end
                ),
                preview_source := coalesce(ap.preview_source, case when pf.preview_png then 'unitypackage' else 'none' end),
                preview_reason := coalesce(ap.preview_reason, ''),
                source_prefab_chain := coalesce(ap.source_prefab_chain, []),
                nested_prefabs := coalesce(ap.nested_prefabs, []),
                blendshapes := coalesce(ap.blendshapes, []),
                materials := coalesce(ap.materials, []),
                attachable_paths := coalesce(ap.attachable_paths, []),
                renderer_nodes := coalesce(ap.renderer_nodes, cast([] as struct(
                    path varchar, name varchar, renderer_type varchar, active boolean,
                    material_names varchar[], shader_names varchar[],
                    vertex_count bigint, bone_count bigint, null_bone_count bigint,
                    missing_material_slots bigint, bounds_center double[], bounds_size double[]
                )[])),
                is_mod_base_variant := coalesce(ap.is_mod_base_variant, regexp_matches(lower(coalesce(pf.path, '')), '(_kisekae|kisekae_prefab|_sotai|sotai\.|_basebody|_modifybase)'))
            )
            order by pf.path, pf.guid
        ) as prefabs
    from {{ ref('stg_booth__products') }} p
    cross join unnest(coalesce(p.packages, [])) as t_pkg(pkg)
    cross join unnest(coalesce(pkg.prefabs, [])) as t_pf(pf)
    left join {{ ref('mart_avatar_prefabs') }} ap
      on ap.source_kind = 'package'
     and ap.product_key = p.product_key
     and ap.package_source = pkg.source
     and ap.package_sha256 = pkg.sha256
     and lower(ap.prefab_guid) = lower(pf.guid)
    group by p.product_key, pkg.source, pkg.sha256
),
packages_rebuilt as (
    select
        p.product_key,
        list(
            struct_pack(
                package_path := pkg.package_path,
                source := pkg.source,
                sha256 := pkg.sha256,
                prefabs := coalesce(pe.prefabs, []),
                assets := coalesce(pkg.assets, []),
                inspection_error := pkg.inspection_error
            )
            order by pkg.package_path, pkg.sha256
        ) as packages
    from {{ ref('stg_booth__products') }} p
    cross join unnest(coalesce(p.packages, [])) as t_pkg(pkg)
    left join prefab_enriched_by_pkg pe
      on pe.product_key = p.product_key
     and pe.package_source = pkg.source
     and pe.package_sha256 = pkg.sha256
    group by p.product_key
),
packages as (
    select p.product_key, pkg.source as source, pkg.sha256 as sha256,
        pkg.prefabs as prefabs, pkg.assets as assets, pkg.inspection_error as inspection_error
    from {{ ref('stg_booth__products') }} p
    left join packages_rebuilt pr using (product_key),
         unnest(coalesce(pr.packages, p.packages, [])) as t(pkg)
),
all_package_prefabs as (
    select distinct
        p.product_key,
        p.source,
        p.sha256,
        prefab.guid,
        prefab.path,
        prefab.role_hint,
        prefab.prefab_role,
        prefab.has_avatar_descriptor,
        prefab.is_mod_base_variant,
        prefab.preview_png,
        prefab.has_skinned_mesh,
        prefab.is_humanoid,
        prefab.inspected
    from packages p, unnest(p.prefabs) as t(prefab)
    where p.inspection_error is null
),
current_prefabs as (
    select distinct product_key, source, sha256, guid
    from all_package_prefabs
    where prefab_role <> 'utility'
),
prefab_counts as (
    select product_key, count(distinct (sha256, guid)) as selectable_prefab_count
    from current_prefabs
    group by product_key
),
authoritative_avatar_products as (
    select product_key
    from all_package_prefabs
    where inspected is true and has_avatar_descriptor is true
    group by product_key
),
mochifitter_data_products as (
    select distinct p.product_key
    from {{ ref('stg_booth__products') }} p
    left join packages pkg using (product_key)
    left join prefab_counts pc on pc.product_key = p.product_key
    where coalesce(pc.selectable_prefab_count, 0) = 0
      and (
          exists (
              select 1 from unnest(coalesce(pkg.assets, [])) as asset_row(asset)
              where starts_with(lower(coalesce(asset_row.asset.path, '')), 'assets/outfitretargetingsystem/')
          )
          or lower(coalesce(p.name, '')) like '%もちふぃった%'
          or lower(coalesce(p.name, '')) like '%mochifitter%'
      )
),
listed_outfit_counts as (
    select c.avatar_product_id, count(distinct outfit.product_key) as listed_outfit_count
    from {{ ref('mart_product_compatibility') }} c
    join {{ ref('stg_booth__products') }} outfit on outfit.product_id = c.outfit_product_id
    join prefab_counts ready on ready.product_key = outfit.product_key and ready.selectable_prefab_count > 0
    where starts_with(outfit.product_key, 'local:') and outfit.saved is true
    group by c.avatar_product_id
),
latest_request as (
    select r.*
    from {{ ref('stg_local__requests') }} r
    where r.decision = 'accepted' and r.saved_at_ns is not null and r.is_current
    qualify rank() over (order by r.saved_at_ns desc) = 1
),
last_avatar as (
    select p.product_key, struct_pack(guid := p.guid, source := p.source, sha256 := p.sha256) as binding
    from latest_request r
    join all_package_prefabs p on p.product_key = r.avatar_product_key and p.guid = r.avatar_prefab_guid
        and p.source = r.avatar_package.source and p.sha256 = r.avatar_package.sha256
    where (select count(*) from latest_request) = 1
),
unique_prefabs as (
    select candidate.product_key,
        first(struct_pack(guid := candidate.guid, source := candidate.source, sha256 := candidate.sha256) order by candidate.source) as binding
    from current_prefabs as candidate
    where not exists (select 1 from packages bad
        where bad.product_key = candidate.product_key and bad.inspection_error is not null)
    group by candidate.product_key having count(distinct (candidate.sha256, candidate.guid)) = 1
),
ranked_avatar_prefabs as (
    select product_key,
        struct_pack(guid := guid, source := source, sha256 := sha256) as binding
    from all_package_prefabs
    qualify row_number() over (
        partition by product_key
        order by
            case
                when (has_avatar_descriptor or prefab_role = 'avatar' or role_hint = 'descriptor_candidate')
                     and prefab_role <> 'utility' then 0
                when prefab_role <> 'utility' then 1
                else 2
            end,
            case when is_mod_base_variant then 0 else 1 end,
            case when strpos(lower(coalesce(path, '')), 'mukuchi') > 0 then 1 else 0 end,
            case when preview_png then 0 else 1 end,
            coalesce(path, ''), guid, source, sha256
    ) = 1
),
ranked_item_prefabs as (
    select product_key,
        struct_pack(guid := guid, source := source, sha256 := sha256) as binding
    from all_package_prefabs
    qualify row_number() over (
        partition by product_key
        order by
            case
                when not (has_avatar_descriptor or prefab_role = 'avatar' or role_hint = 'descriptor_candidate')
                     and prefab_role <> 'utility' then 0
                when prefab_role <> 'utility' then 1
                else 2
            end,
            case when coalesce(has_skinned_mesh, false) then 0 else 1 end,
            case when coalesce(is_humanoid, false) then 0 else 1 end,
            case when preview_png then 0 else 1 end,
            coalesce(path, ''), guid, source, sha256
    ) = 1
),
prefab_strip_candidates as (
    select product_key,
        coalesce(
            list(distinct lower(guid) order by lower(guid)) filter (
                where guid is not null
                  and prefab_role <> 'utility'
                  and (not coalesce(inspected, false) or coalesce(has_skinned_mesh, false))
            ),
            cast([] as varchar[])
        ) as clothing_trigger_guids,
        coalesce(
            list(distinct lower(guid) order by lower(guid)) filter (where guid is not null and coalesce(has_skinned_mesh, false) and coalesce(is_humanoid, false)),
            cast([] as varchar[])
        ) as humanoid_skinned_guids
    from all_package_prefabs
    group by product_key
),
requested_items as (
    select r.selection_id, unnest(r.items) as item
    from successful r
),
matched_selections as (
    select i.selection_id
    from requested_items i
    left join all_package_prefabs p on p.product_key = i.item.product_key
        and p.guid = i.item.prefab_guid
        and p.source = i.item.package.source and p.sha256 = i.item.package.sha256
    group by i.selection_id
    having count(*) = count(p.guid)
),
current_combinations as (
    select r.avatar_product_key, r.avatar_prefab_guid, r.avatar_package, r.items,
        r.fit_mode, r.source_character, r.target_character, r.profile_id,
        r.remove_objects, r.floor_adjust_offset, r.overrides,
        r.selection_id, r.saved_at_ns
    from successful r
    join matched_selections m on m.selection_id = r.selection_id
    join all_package_prefabs a on a.product_key = r.avatar_product_key and a.guid = r.avatar_prefab_guid
        and a.source = r.avatar_package.source and a.sha256 = r.avatar_package.sha256
    qualify row_number() over (
        partition by r.avatar_product_key, r.avatar_prefab_guid, r.request_hash
        order by r.saved_at_ns desc nulls last, r.selection_id desc
    ) = 1
),
combinations as (
    select avatar_product_key,
        list(struct_pack(
            selection_id := selection_id,
            avatar_product_key := avatar_product_key,
            avatar_prefab_guid := avatar_prefab_guid,
            avatar_package := avatar_package,
            items := items,
            fit_mode := fit_mode,
            source_character := source_character,
            target_character := target_character,
            profile_id := profile_id,
            remove_objects := remove_objects,
            floor_adjust_offset := floor_adjust_offset,
            overrides := overrides
        ) order by saved_at_ns desc nulls last, selection_id desc) as bindings
    from current_combinations group by avatar_product_key
),
bindings as (
    select avatar_product_key as product_key, avatar_prefab_guid as guid, avatar_package as package, 'avatar' as role
    from successful
    union all
    select item.product_key, item.prefab_guid, item.package, 'item'
    from successful, unnest(items) as t(item)
),
current_bindings as (
    select distinct b.product_key, b.role, b.guid, b.package.source as source, b.package.sha256 as sha256
    from bindings b
    join all_package_prefabs p
      on p.product_key = b.product_key and p.source = b.package.source
      and p.sha256 = b.package.sha256 and p.guid = b.guid
),
preferred as (
    select product_key, role, case when count(*) = 1 then first(struct_pack(guid := guid, source := source, sha256 := sha256)) end as binding
    from current_bindings group by product_key, role
),
product_base as (
select p.* exclude (packages),
       a.binding as previous_avatar,
       i.binding as previous_item,
       u.binding as single_prefab,
       coalesce(a.binding, recent.binding, u.binding, rav.binding) as default_avatar_prefab,
       coalesce(i.binding, u.binding, rit.binding) as default_item_prefab,
       c.bindings as known_combinations,
       recent.binding as last_avatar,
       coalesce(psc.clothing_trigger_guids, cast([] as varchar[])) as clothing_trigger_guids,
       coalesce(psc.humanoid_skinned_guids, cast([] as varchar[])) as humanoid_skinned_guids,
       coalesce(d.roles, []) as dictionary_roles,
       coalesce(l.avatar_product_ids, []) as listed_avatar_product_ids,
       case
            when a.binding is not null or recent.binding is not null then 'avatar'
            when auth_av.product_key is not null and d.role is null
                 and coalesce(p.product_type, '') not in ('3D衣装', '3D靴', '3D衣装・装飾品', '3D髪型', '3D装飾品', '3D小道具') then 'avatar'
            when i.binding is not null and coalesce(p.product_type, '') not in ('3D衣装','3D髪型','3D靴','3D装飾品','3D衣装・装飾品') then 'item'
            when d.role is not null then d.role
            when p.product_type in ('3Dキャラクター','3D キャラクター') then 'avatar'
            when p.product_type in ('3D衣装','3D靴','3D衣装・装飾品') then 'clothing'
            when p.product_type = '3D髪型' then 'hair'
            when p.product_type = '3D装飾品' then 'accessory'
            when p.product_type = '3D小道具' then 'item'
            when p.product_type in ('3Dツール・システム','ソフトウェア','3Dテクスチャ') then 'tool'
            when mfd.product_key is not null then 'tool'
            when p.product_type in ('3D環境・ワールド','漫画','小説','小説・ライトノベル','音楽一般','技術書','イラスト（その他）','ゲーム関連商品','TRPG','マーダーミステリー','テーブルゲーム','PCゲーム','音声作品') then 'excluded'
            when p.product_type = '3Dモデル（その他）' and coalesce(pc.selectable_prefab_count, 0) > 0 then 'item'
            else 'unknown' end as selection_role,
       coalesce(len(coalesce(pr.packages, p.packages)), 0) as package_count,
       coalesce(pr.packages, p.packages, []) as packages
from {{ ref('stg_booth__products') }} p
left join packages_rebuilt pr on pr.product_key = p.product_key
left join prefab_counts pc on pc.product_key = p.product_key
left join authoritative_avatar_products auth_av on auth_av.product_key = p.product_key
left join mochifitter_data_products mfd on mfd.product_key = p.product_key
left join dictionary_roles d on d.product_id = p.product_id
left join listed_compatibility l on l.product_id = p.product_id
left join unique_prefabs u on u.product_key = p.product_key
left join ranked_avatar_prefabs rav on rav.product_key = p.product_key
left join ranked_item_prefabs rit on rit.product_key = p.product_key
left join prefab_strip_candidates psc on psc.product_key = p.product_key
left join last_avatar recent on recent.product_key = p.product_key
left join combinations c on c.avatar_product_key = p.product_key
left join preferred a on a.product_key = p.product_key and a.role = 'avatar'
left join preferred i on i.product_key = p.product_key and i.role = 'item'
where not (
    starts_with(p.product_key, 'booth:')
    and exists (
        select 1 from {{ ref('stg_booth__products') }} owned
        where starts_with(owned.product_key, 'local:')
          and owned.product_id = p.product_id
          and owned.purchased is true
    )
)),
readiness as (
    select p.*, coalesce(pc.selectable_prefab_count, 0) as selectable_prefab_count,
        coalesce(loc.listed_outfit_count, 0) as listed_outfit_count
    from product_base p
    left join prefab_counts pc using (product_key)
    left join listed_outfit_counts loc on loc.avatar_product_id = p.product_id
),
actions as (
    select * exclude (clothing_trigger_guids, humanoid_skinned_guids),
        case
            when selection_role = 'avatar' then 'select_avatar'
            when selection_role in ('clothing', 'hair', 'accessory', 'item') then 'toggle_item'
            else 'none'
        end as selection_action,
        selection_role = 'avatar' and selectable_prefab_count > 0 as can_select_avatar,
        selection_role in ('clothing', 'hair', 'accessory', 'item') and selectable_prefab_count > 0 as can_add_item,
        true as can_remove_item,
        (
            (
                selection_role = 'clothing'
                and coalesce(product_type, '') <> '3D靴'
                and (len(clothing_trigger_guids) > 0 or selectable_prefab_count = 0)
            )
            or (
                selection_role not in ('avatar', 'hair', 'accessory', 'tool', 'excluded')
                and coalesce(product_type, '') <> '3D靴'
                and len(humanoid_skinned_guids) > 0
            )
        ) as triggers_base_clothing_strip,
        case
            when selection_role = 'clothing' and coalesce(product_type, '') <> '3D靴' then clothing_trigger_guids
            when selection_role not in ('avatar', 'hair', 'accessory', 'tool', 'excluded') and coalesce(product_type, '') <> '3D靴' then humanoid_skinned_guids
            else cast([] as varchar[])
        end as strip_trigger_prefab_guids
    from readiness
)
select *,
    (can_select_avatar or can_add_item) as is_selectable,
    case
        when selection_role = 'unknown' then '商品分類を確認してください'
        when selection_action = 'none' then '改変対象外です'
        when selectable_prefab_count = 0 and package_count = 0 then 'UnityPackageをBOOTHから保存すると選べます'
        when selectable_prefab_count = 0 then '選択できるアバター・衣装データがありません'
        else null
    end as selection_block_reason,
    case
        when selection_role = 'unknown' then '分類要確認'
        when selection_action = 'none' then '対象外'
        when selectable_prefab_count = 0 and package_count = 0 then '未保存・準備中'
        when selectable_prefab_count = 0 then '準備中'
        when len(listed_avatar_product_ids) > 0 then '公開対応表に記載'
        when previous_avatar is not null or previous_item is not null or last_avatar is not null then '過去使用'
        when single_prefab is not null then 'すぐ選べる'
        else '候補あり'
    end as selection_status,
    case
        when selection_role = 'avatar' and can_select_avatar and listed_outfit_count > 0
            then 'アバター · 対応衣装 ' || listed_outfit_count::varchar || '件'
        when selection_role = 'avatar' and can_select_avatar then 'アバター · すぐ選べる'
        when selection_role = 'clothing' and can_add_item and len(listed_avatar_product_ids) > 0
            then '衣装・靴 · 公開対応あり'
        when selection_role = 'clothing' and can_add_item then '衣装・靴'
        when selection_role = 'hair' and can_add_item then '髪型'
        when selection_role = 'accessory' and can_add_item then '装飾品'
        when selection_role = 'item' and can_add_item then '小道具'
        when selection_action != 'none' and package_count = 0 then 'BOOTHから保存すると選べます'
        when selection_action != 'none' then '選択できるパーツが見つかりません'
        when selection_role = 'tool' then '補助ツール'
        when selection_role = 'excluded' then '改変対象外'
        else '分類要確認'
    end as card_subtitle
from actions
