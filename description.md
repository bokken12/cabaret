Share one implementation between create and create_parent

create and create_parent now both go through create_between, which claims the id, merges the parents, sets title, parents and owners, and with a child given makes the new change its only parent. create_parent now refuses, like create, when the parents it takes from the child are unfixed.