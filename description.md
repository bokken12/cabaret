Sync fetched every branch and log of origin's but never let go of one origin had deleted. The refs that track them piled up, and a stale `a` blocked fetching a new `a/b`. It now deletes them before receiving anything.

One kind stays: a tracking ref whose branch also exists here. It is how sync tells a branch deleted on origin from one origin never had. The first is not pushed back unless someone has committed to it since, which was already so and is now tested.
