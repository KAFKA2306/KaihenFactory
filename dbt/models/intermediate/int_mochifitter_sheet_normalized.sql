{{ config(materialized='view') }}

{# Community sheet rows with a comparable key. Status class: official / unofficial / possible / upcoming. #}
select
    tab,
    row_no,
    avatar_name,
    shop_name,
    status,
    case
        when tab = 'Unofficial Profiles' then 'unofficial'
        when tab = 'Possible Conversions' then 'possible_only'
        when tab = 'Upcoming Avatars' then 'upcoming'
        when status like 'Official%' then 'official'
        when status like 'Unofficial%' then 'unofficial'
        else 'other'
    end as status_class,
    creator_name,
    provider_name,
    profile_url,
    source_url,
    retrieved_on,
    nullif(regexp_replace(lower(avatar_name), '[^a-z0-9]+', '', 'g'), '') as sheet_key
from {{ ref('stg_mochifitter__community_sheet') }}
