-- Run with psql -v ON_ERROR_STOP=1 against a migrated test database.
BEGIN;
DO $$
DECLARE a uuid := gen_random_uuid(); b uuid := gen_random_uuid(); p uuid := gen_random_uuid(); t uuid := gen_random_uuid();
BEGIN
  INSERT INTO users(id,name,email,password_hash) VALUES
    (a,'Ember',a::text || '@demo.test','unused'),(b,'Jade',b::text || '@demo.test','unused');
  INSERT INTO projects(id,owner_id,name) VALUES(p,a,'Fieldwork');
  INSERT INTO project_members(project_id,user_id) VALUES (p,a);
  INSERT INTO tasks(id,title,created_by,project_id,assignee_id) VALUES (t,'Shared',a,p,a);
  BEGIN
    UPDATE tasks SET assignee_id=b WHERE id=t;
    RAISE EXCEPTION 'nonmember assignment allowed';
  EXCEPTION WHEN foreign_key_violation THEN NULL;
  END;
  BEGIN
    INSERT INTO tasks(id,title,created_by, parent_id) VALUES(gen_random_uuid(),'Private',b,t);
    RAISE EXCEPTION 'cross-project parent allowed';
  EXCEPTION WHEN check_violation THEN NULL;
  END;
  INSERT INTO focus_sessions(id,user_id,kind,duration_seconds,status,remaining_seconds)
    VALUES (gen_random_uuid(),a,'work',1500,'paused',1180);
  BEGIN
    INSERT INTO focus_sessions(id,user_id,kind,duration_seconds,status,remaining_seconds,ends_at)
      VALUES (gen_random_uuid(),a,'work',1500,'active',1500,now()+interval '25 minutes');
    RAISE EXCEPTION 'second concurrent session allowed';
  EXCEPTION WHEN unique_violation THEN NULL;
  END;
  BEGIN
    INSERT INTO moods(user_id,date,score) VALUES(a,current_date,11);
    RAISE EXCEPTION 'invalid mood allowed';
  EXCEPTION WHEN check_violation THEN NULL;
  END;
END $$;
ROLLBACK;
