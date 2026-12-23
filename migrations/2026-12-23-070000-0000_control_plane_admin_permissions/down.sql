ALTER DOMAIN admin_permission_method
  DROP CONSTRAINT admin_permission_method_of_a_permissioned_rpc;

ALTER DOMAIN admin_permission_method
  ADD CONSTRAINT admin_permission_method_of_a_permissioned_rpc CHECK (
    VALUE IN (
      '/garimpo.admin.v1.AdminService/GrantPermission',
      '/garimpo.admin.v1.AdminService/RevokePermission',
      '/garimpo.admin.v1.AdminService/ListPermissions',
      '/garimpo.admin.v1.AdminService/SetCronEnabled',
      '/garimpo.admin.v1.AdminService/ListCrons'
    )
  );

ALTER DOMAIN admin_method
  DROP CONSTRAINT admin_method_of_the_admin_service;

ALTER DOMAIN admin_method
  ADD CONSTRAINT admin_method_of_the_admin_service CHECK (
    VALUE ~ (
      '^/garimpo\.(admin\.v1\.AdminService|'
      || 'v1\.(SchedulesService|ObservabilityService|DataSourcesService|ProjectAnalysisService'
      || '|LoopsService))/'
      || '[A-Z][A-Za-z0-9]{0,63}$'
    )
  );
