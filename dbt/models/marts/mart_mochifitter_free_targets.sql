{{ config(materialized='table') }}

with owned_products as (
    select
        product_id,
        min(product_key) as product_key,
        min(name) as product_name,
        bool_or(selection_role = 'avatar') as is_avatar
    from {{ ref('mart_products') }}
    where saved is true
      and starts_with(product_key, 'local:')
      and nullif(trim(coalesce(product_id, '')), '') is not null
    group by product_id
),
local_configs as (
    select
        lower(config_kind) as config_kind,
        source_char_key,
        target_char_key
    from {{ ref('stg_local__mochifitter_configs') }}
    where is_temp is not true
),
profiles_normalized as (
    select
        mp.*,
        op_av.product_key as avatar_product_key,
        op_av.product_id is not null as owned_avatar,
        op_dl.product_id is not null as product_saved
    from {{ ref('int_mochifitter_profiles_normalized') }} mp
    left join owned_products op_av on op_av.product_id = mp.avatar_product_id
    left join owned_products op_dl on op_dl.product_id = mp.download_product_id
),
convertible_counts as (
    select
        profile_id,
        count(distinct item_product_key) as convertible_item_count
    from (
        select source_profile_id as profile_id, item_product_key
        from {{ ref('mart_combinations') }}
        where compatibility_tier = 'convertible' and source_profile_id is not null
        union all
        select target_profile_id as profile_id, item_product_key
        from {{ ref('mart_combinations') }}
        where compatibility_tier = 'convertible' and target_profile_id is not null
    ) s
    group by profile_id
),
evaluated as (
    select
        p.profile_id,
        p.avatar_product_id,
        p.avatar_product_key,
        p.avatar_name,
        p.derived_char_key as avatar_name_key,
        p.profile_version,
        p.download_product_id,
        p.download_url,
        coalesce(nullif(p.download_host, ''), case when p.download_product_id is not null then 'booth.pm' else '' end) as download_host,
        coalesce(nullif(p.url_kind, ''), case when p.download_product_id is not null then 'booth' else 'none' end) as url_kind,
        p.free,
        p.official,
        p.forward,
        p.reverse,
        p.owned_avatar,
        p.product_saved,
        p.forward is true and exists (
            select 1 from local_configs lc
            where lc.config_kind = 'from_template' and lc.target_char_key = p.derived_char_key
        ) as forward_config_found,
        p.reverse is true and exists (
            select 1 from local_configs lc
            where lc.config_kind = 'to_template' and lc.source_char_key = p.derived_char_key
        ) as reverse_config_found,
        coalesce(cc.convertible_item_count, 0) as convertible_item_count
    from profiles_normalized p
    left join convertible_counts cc on cc.profile_id = p.profile_id
)
select
    profile_id,
    avatar_product_id,
    avatar_product_key,
    avatar_name,
    avatar_name_key,
    profile_version,
    download_product_id,
    download_url,
    download_host,
    url_kind,
    free,
    official,
    forward,
    reverse,
    owned_avatar,
    product_saved,
    (forward_config_found or reverse_config_found) as installed_locally,
    (not product_saved and not installed_locally) as missing_local,
    convertible_item_count,
    (
        (case when owned_avatar then 1000 else 0 end)
        + (case when free then 200 else 0 end)
        + (convertible_item_count * 10)
        + (case when official then 50 else 0 end)
        + (case when url_kind = 'booth' then 20 when url_kind = 'external' then 10 else 0 end)
    ) as priority_score,
    trim(concat_ws(' / ',
        case when owned_avatar then '所持アバター' end,
        case when free then '無料' else '有料/要確認' end,
        case when installed_locally then 'Unity導入済'
             when product_saved then 'BOOTH保存済'
             else '未導入' end,
        case when convertible_item_count > 0 then '着せ替え候補 ' || convertible_item_count::varchar || '件' end
    )) as priority_reason,
    forward_config_found,
    reverse_config_found
from evaluated
where nullif(trim(coalesce(download_url, '')), '') is not null
order by priority_score desc, avatar_name, profile_id
