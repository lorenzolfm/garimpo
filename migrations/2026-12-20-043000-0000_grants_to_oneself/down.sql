ALTER TABLE admin_user_permissions
  ADD CONSTRAINT admin_user_permissions_not_granted_to_oneself CHECK (
    granted_by_admin_user_id <> admin_user_id
  );
