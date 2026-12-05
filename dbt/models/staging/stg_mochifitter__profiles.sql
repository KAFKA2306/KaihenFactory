{# Directory metadata only, personal use: https://mochifitter.eringi.me/terms.html
   Source: https://github.com/eringiriri/mochifitter_list/blob/18a1a389398b122855059f692bd910cf55e652df/data/profiles.json #}
{% if env_var('KAIHEN_MOCHI_READY', '0') == '1' %}
with profiles as (
    select unnest(profiles) as p
    from read_json('{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/mochifitter-profiles.json',
        columns = {profiles: 'struct(id varchar, avatarNameUrl varchar, downloadLocation varchar, pricing varchar, forwardSupport boolean, reverseSupport boolean, profileVersion varchar)[]'})
), parsed as (
    select nullif(regexp_extract(p.avatarNameUrl, '^https://([a-zA-Z0-9-]+[.])?booth[.]pm/(ja/|en/|ko/|zh-cn/)?items/([0-9]+)([/?#].*)?$', 3), '') as product_id,
           p.id as profile_id, p.downloadLocation as download_url,
           p.forwardSupport as forward_support, p.reverseSupport as reverse_support,
           p.profileVersion as profile_version
    from profiles
    where p.pricing = '無料'
      and (p.forwardSupport is true or p.reverseSupport is true)
      and regexp_full_match(p.downloadLocation, 'https://([a-zA-Z0-9-]+[.])?booth[.]pm/(ja/|en/|ko/|zh-cn/)?items/[0-9]+/?')
)
select distinct * from parsed where product_id is not null
{% else %}
select cast(null as varchar) as product_id, cast(null as varchar) as profile_id,
       cast(null as varchar) as download_url, cast(null as boolean) as forward_support,
       cast(null as boolean) as reverse_support, cast(null as varchar) as profile_version
where false
{% endif %}
