with project_assets as (
    select
        guid as asset_guid,
        asset_path,
        asset_type,
        importer,
        source_scope,
        package_name,
        package_version,
        asset_sha256,
        coalesce(dependency_guids, []) as dependency_guids,
        coalesce(script_guids, []) as script_guids
    from {{ ref('stg_local__assets') }}
),
booth_package_assets as (
    select distinct
        p.product_key,
        p.product_id,
        coalesce(nullif(p.name, ''), p.product_key) as product_name,
        package_row.pkg.package_path,
        package_row.pkg.source as package_source,
        package_row.pkg.sha256 as package_sha256,
        asset_row.asset.guid as asset_guid,
        asset_row.asset.path as booth_asset_path
    from {{ ref('stg_booth__products') }} p,
         unnest(coalesce(p.packages, [])) as package_row(pkg),
         unnest(coalesce(package_row.pkg.assets, [])) as asset_row(asset)
    where starts_with(p.product_key, 'local:')
      and package_row.pkg.inspection_error is null
),
distinct_booth_guids as (
    select distinct asset_guid
    from booth_package_assets
),
exact_booth_matches as (
    select
        pa.asset_guid,
        list(
            struct_pack(
                product_key := b.product_key,
                product_id := b.product_id,
                product_name := b.product_name,
                package_path := b.package_path,
                package_source := b.package_source,
                package_sha256 := b.package_sha256,
                asset_path := b.booth_asset_path
            )
            order by b.product_key, b.package_source, b.package_sha256
        ) as booth_provenance,
        list(distinct b.product_key order by b.product_key) as booth_product_keys,
        list(distinct b.package_source order by b.package_source) as booth_package_sources
    from project_assets pa
    join booth_package_assets b
      on b.asset_guid = pa.asset_guid
     and lower(b.booth_asset_path) = lower(pa.asset_path)
    group by pa.asset_guid
),
mismatch_booth_matches as (
    select
        pa.asset_guid,
        list(
            struct_pack(
                product_key := b.product_key,
                product_id := b.product_id,
                product_name := b.product_name,
                package_path := b.package_path,
                package_source := b.package_source,
                package_sha256 := b.package_sha256,
                booth_asset_path := b.booth_asset_path
            )
            order by b.product_key, b.package_source, b.booth_asset_path
        ) as guid_path_mismatch_packages
    from project_assets pa
    join booth_package_assets b
      on b.asset_guid = pa.asset_guid
     and lower(b.booth_asset_path) <> lower(pa.asset_path)
    group by pa.asset_guid
),
dependency_gaps as (
    select
        pa.asset_guid,
        coalesce(
            list(distinct d.dep_guid order by d.dep_guid)
                filter (where d.dep_guid is not null and dep.asset_guid is null),
            []
        ) as missing_dependency_guids,
        coalesce(
            list(distinct d.dep_guid order by d.dep_guid)
                filter (where d.dep_guid is not null and dep.asset_guid is null and bg.asset_guid is not null),
            []
        ) as resolvable_from_booth_guids
    from project_assets pa
    left join unnest(pa.dependency_guids) as d(dep_guid) on true
    left join project_assets dep on dep.asset_guid = d.dep_guid
    left join distinct_booth_guids bg on bg.asset_guid = d.dep_guid
    group by pa.asset_guid
),
script_gaps as (
    select
        pa.asset_guid,
        coalesce(
            list(distinct s.script_guid order by s.script_guid)
                filter (where s.script_guid is not null and sdep.asset_guid is null),
            []
        ) as missing_script_guids
    from project_assets pa
    left join unnest(pa.script_guids) as s(script_guid) on true
    left join project_assets sdep on sdep.asset_guid = s.script_guid
    group by pa.asset_guid
)
select
    pa.asset_guid,
    pa.asset_path,
    pa.asset_type,
    pa.importer,
    pa.source_scope,
    pa.package_name,
    pa.package_version,
    pa.asset_sha256,
    pa.dependency_guids,
    len(pa.dependency_guids) as dependency_count,
    pa.script_guids,
    coalesce(dg.missing_dependency_guids, []) as missing_dependency_guids,
    len(coalesce(dg.missing_dependency_guids, [])) as missing_dependency_count,
    coalesce(dg.resolvable_from_booth_guids, []) as resolvable_from_booth_guids,
    coalesce(sg.missing_script_guids, []) as missing_script_guids,
    case when len(coalesce(ebm.booth_product_keys, [])) = 1 then ebm.booth_product_keys[1] end as booth_product_key,
    coalesce(ebm.booth_product_keys, []) as booth_product_keys,
    coalesce(ebm.booth_package_sources, []) as booth_package_sources,
    coalesce(ebm.booth_provenance, []) as booth_provenance,
    coalesce(mbm.guid_path_mismatch_packages, []) as guid_path_mismatch_packages,
    case
        when pa.source_scope = 'packages' then 'unity_vpm_package'
        when pa.source_scope = 'package_cache' then 'unity_package_cache'
        when starts_with(pa.asset_path, 'Assets/KaihenFactory/')
          or starts_with(pa.asset_path, 'Assets/Uploader/KaihenFactory/') then 'kaihen_generated'
        when len(coalesce(ebm.booth_provenance, [])) > 0 then 'booth_imported'
        when len(coalesce(mbm.guid_path_mismatch_packages, [])) > 0 then 'booth_guid_path_mismatch'
        else 'local_project_asset'
    end as origin_kind,
    case
        when pa.source_scope = 'packages' then 'VPM/Package: ' || coalesce(pa.package_name, '-') || coalesce('@' || nullif(pa.package_version, ''), '')
        when pa.source_scope = 'package_cache' then 'PackageCache: ' || coalesce(pa.package_name, '-') || coalesce('@' || nullif(pa.package_version, ''), '')
        when starts_with(pa.asset_path, 'Assets/KaihenFactory/')
          or starts_with(pa.asset_path, 'Assets/Uploader/KaihenFactory/') then 'KaihenFactory生成資産'
        when len(coalesce(ebm.booth_provenance, [])) > 0 then 'BOOTH取り込み (' || array_to_string(ebm.booth_product_keys, ', ') || ')'
        when len(coalesce(mbm.guid_path_mismatch_packages, [])) > 0 then 'GUID一致・パス相違のBOOTH候補あり'
        else 'プロジェクト内ローカル資産'
    end as provenance_summary
from project_assets pa
left join exact_booth_matches ebm using (asset_guid)
left join mismatch_booth_matches mbm using (asset_guid)
left join dependency_gaps dg using (asset_guid)
left join script_gaps sg using (asset_guid)
