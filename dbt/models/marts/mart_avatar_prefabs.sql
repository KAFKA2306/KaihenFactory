{{ config(materialized='table') }}

with inspections_ranked as (
    select *,
        (nullif(trim(coalesce(error, '')), '') is null) as is_ok,
        row_number() over (
            partition by source_kind, coalesce(package_sha256, ''), lower(prefab_guid)
            order by (nullif(trim(coalesce(error, '')), '') is null) desc, coalesce(preview_png, false) desc, prefab_path
        ) as rn
    from {{ ref('stg_local__prefab_inspections') }}
),
inspections as (
    select * exclude (rn)
    from inspections_ranked
    where rn = 1
),
package_prefabs as (
    select
        'package' as source_kind,
        p.product_key,
        p.product_id,
        p.name as product_name,
        p.product_type,
        p.saved,
        pkg.source as package_source,
        pkg.sha256 as package_sha256,
        lower(pf.guid) as prefab_guid,
        pf.path as prefab_path,
        coalesce(pf.preview_png, false) as pkg_preview_png,
        coalesce(nullif(pf.role_hint, ''), 'unknown') as role_hint,
        coalesce(pf.has_mesh_hint, false) as has_mesh_hint,
        coalesce(pf.has_ma_or_vf_hint, false) as has_ma_or_vf_hint,
        insp.prefab_guid is not null as has_inspection_row,
        coalesce(insp.is_ok, false) as inspected,
        coalesce(insp.prefab_asset_type, '') as prefab_asset_type,
        coalesce(insp.has_avatar_descriptor, false) as insp_avatar_descriptor,
        coalesce(insp.has_pipeline_manager, false) as has_pipeline_manager,
        coalesce(insp.has_animator, false) as has_animator,
        coalesce(insp.is_humanoid, false) as is_humanoid,
        coalesce(insp.has_skinned_mesh, false) as has_skinned_mesh,
        coalesce(insp.has_mesh_renderer, false) as has_mesh_renderer,
        coalesce(insp.has_modular_avatar, false) as has_modular_avatar,
        coalesce(insp.has_vrcfury, false) as has_vrcfury,
        coalesce(insp.missing_scripts, 0) as missing_scripts,
        coalesce(insp.preview_png, false) as insp_preview_png,
        coalesce(nullif(insp.preview_source, ''), 'none') as insp_preview_source,
        coalesce(insp.preview_reason, '') as insp_preview_reason,
        coalesce(insp.error, '') as inspection_error,
        coalesce(insp.source_prefab_chain, []) as source_prefab_chain,
        coalesce(insp.nested_prefabs, []) as nested_prefabs,
        coalesce(insp.blendshapes, []) as blendshapes,
        coalesce(insp.materials, []) as materials,
        coalesce(insp.attachable_paths, []) as attachable_paths,
        coalesce(insp.renderer_nodes, cast([] as struct(
            path varchar, name varchar, renderer_type varchar, active boolean,
            material_names varchar[], shader_names varchar[],
            vertex_count bigint, bone_count bigint, null_bone_count bigint,
            missing_material_slots bigint, bounds_center double[], bounds_size double[]
        )[])) as renderer_nodes
    from {{ ref('stg_booth__products') }} p
    cross join unnest(coalesce(p.packages, [])) as t_pkg(pkg)
    cross join unnest(coalesce(pkg.prefabs, [])) as t_pf(pf)
    left join inspections insp
      on insp.source_kind = 'package'
     and insp.package_sha256 = pkg.sha256
     and lower(insp.prefab_guid) = lower(pf.guid)
    where pkg.inspection_error is null
),
asset_prefabs as (
    select
        'asset' as source_kind,
        cast(null as varchar) as product_key,
        cast(null as varchar) as product_id,
        cast(null as varchar) as product_name,
        cast(null as varchar) as product_type,
        cast(null as boolean) as saved,
        'assets' as package_source,
        '' as package_sha256,
        lower(a.guid) as prefab_guid,
        a.asset_path as prefab_path,
        false as pkg_preview_png,
        'unknown' as role_hint,
        false as has_mesh_hint,
        false as has_ma_or_vf_hint,
        insp.prefab_guid is not null as has_inspection_row,
        coalesce(insp.is_ok, false) as inspected,
        coalesce(insp.prefab_asset_type, '') as prefab_asset_type,
        coalesce(insp.has_avatar_descriptor, false) as insp_avatar_descriptor,
        coalesce(insp.has_pipeline_manager, false) as has_pipeline_manager,
        coalesce(insp.has_animator, false) as has_animator,
        coalesce(insp.is_humanoid, false) as is_humanoid,
        coalesce(insp.has_skinned_mesh, false) as has_skinned_mesh,
        coalesce(insp.has_mesh_renderer, false) as has_mesh_renderer,
        coalesce(insp.has_modular_avatar, false) as has_modular_avatar,
        coalesce(insp.has_vrcfury, false) as has_vrcfury,
        coalesce(insp.missing_scripts, 0) as missing_scripts,
        coalesce(insp.preview_png, false) as insp_preview_png,
        coalesce(nullif(insp.preview_source, ''), 'none') as insp_preview_source,
        coalesce(insp.preview_reason, '') as insp_preview_reason,
        coalesce(insp.error, '') as inspection_error,
        coalesce(insp.source_prefab_chain, []) as source_prefab_chain,
        coalesce(insp.nested_prefabs, []) as nested_prefabs,
        coalesce(insp.blendshapes, []) as blendshapes,
        coalesce(insp.materials, []) as materials,
        coalesce(insp.attachable_paths, []) as attachable_paths,
        coalesce(insp.renderer_nodes, cast([] as struct(
            path varchar, name varchar, renderer_type varchar, active boolean,
            material_names varchar[], shader_names varchar[],
            vertex_count bigint, bone_count bigint, null_bone_count bigint,
            missing_material_slots bigint, bounds_center double[], bounds_size double[]
        )[])) as renderer_nodes
    from {{ ref('stg_local__assets') }} a
    left join inspections insp
      on insp.source_kind = 'asset'
     and coalesce(insp.package_sha256, '') = ''
     and lower(insp.prefab_guid) = lower(a.guid)
    where a.source_scope = 'assets'
      and lower(a.asset_path) like '%.prefab'
),
unioned as (
    select * from package_prefabs
    union all
    select * from asset_prefabs
)
select
    source_kind,
    product_key,
    product_id,
    product_name,
    product_type,
    saved,
    package_source,
    package_sha256,
    prefab_guid,
    prefab_path,
    has_inspection_row,
    inspected,
    prefab_asset_type,
    case
        when inspected then insp_avatar_descriptor
        else role_hint in ('avatar', 'descriptor_candidate')
    end as has_avatar_descriptor,
    has_pipeline_manager,
    has_animator,
    is_humanoid,
    has_skinned_mesh,
    has_mesh_renderer,
    has_modular_avatar,
    has_vrcfury,
    missing_scripts,
    role_hint,
    has_mesh_hint,
    has_ma_or_vf_hint,
    case
        when inspected then
            case
                when insp_avatar_descriptor then 'avatar'
                when has_modular_avatar or has_vrcfury or has_skinned_mesh or has_mesh_renderer then 'wearable'
                else 'utility'
            end
        else
            case
                when role_hint in ('avatar', 'descriptor_candidate') then 'avatar'
                when role_hint in ('wearable', 'clothing', 'hair', 'accessory') then 'wearable'
                when has_mesh_hint or has_ma_or_vf_hint then 'wearable'
                else 'unknown'
            end
    end as prefab_role,
    (pkg_preview_png or insp_preview_png) as preview_png,
    case
        when pkg_preview_png then 'unitypackage'
        when insp_preview_png then case when insp_preview_source = 'none' then 'unity_asset_preview' else insp_preview_source end
        else 'none'
    end as preview_source,
    case
        when pkg_preview_png or insp_preview_png then ''
        when nullif(trim(insp_preview_reason), '') is not null then insp_preview_reason
        when inspected and not has_skinned_mesh and not has_mesh_renderer then '描画可能なMeshがない構成用Prefabです'
        when has_inspection_row and nullif(trim(inspection_error), '') is not null then 'Unity Prefab検査エラー: ' || inspection_error
        else 'Unity Prefab検査待ち'
    end as preview_reason,
    inspection_error,
    source_prefab_chain,
    nested_prefabs,
    blendshapes,
    materials,
    attachable_paths,
    renderer_nodes,
    regexp_matches(lower(coalesce(prefab_path, '')), '(_kisekae|kisekae_prefab|_sotai|sotai\.|_basebody|_modifybase)') as is_mod_base_variant
from unioned
