|   | Operation | Charybdis call | Driver alone | Charybdis | Difference (95% CI) |
|---|-----------|----------------|-------------:|----------:|--------------------:|
|  | Insert | `user.insert()` | 21.9 µs | 22.4 µs | +2.4% (−0.2% to +5.2%) |
|  | Insert if not exists (LWT) | `user.insert_if_not_exists()` | 2.90 ms | 2.97 ms | +2.5% (−2.6% to +7.8%) |
| 🔴 | Insert with callbacks | `user.insert_cb(&extension)` | 21.2 µs | 21.6 µs | +1.8% (+1.0% to +2.7%) |
| 🔴 | Update | `user.update()` | 20.9 µs | 21.1 µs | +1.0% (+0.4% to +1.6%) |
|  | Update a partial model | `partial_user!(..).update()` | 17.8 µs | 17.9 µs | +0.3% (−0.5% to +1.2%) |
|  | Delete | `user.delete()` | 18.4 µs | 18.5 µs | +0.5% (−0.2% to +1.2%) |
| 🔴 | Delete a partition | `Post::delete_by_community_id(id)` | 18.1 µs | 18.4 µs | +1.5% (+0.6% to +2.4%) |
| 🔴 | Push to a set | `user.push_tags(tags)` | 18.2 µs | 18.3 µs | +0.8% (+0.1% to +1.6%) |
| 🔴 | Pull from a set | `user.pull_tags(tags)` | 18.3 µs | 18.5 µs | +1.4% (+0.3% to +2.4%) |
| 🔴 | Increment a counter | `counter.increment_likes(1)` | 21.9 µs | 22.1 µs | +0.9% (+0.3% to +1.5%) |
|  | Decrement a counter | `counter.decrement_likes(1)` | 22.1 µs | 22.3 µs | +0.8% (+0.0% to +1.6%) |
| 🔴 | Find by primary key | `User::find_by_id(id)` | 19.7 µs | 19.9 µs | +1.0% (+0.3% to +1.7%) |
|  | Find first in a partition | `Post::find_first_by_community_id(id)` | 24.2 µs | 24.3 µs | +0.4% (−0.1% to +1.0%) |
|  | Find by global secondary index | `Member::find_first_by_email(email)` | 25.7 µs | 25.8 µs | +0.6% (−0.2% to +1.4%) |
|  | Find by local secondary index (10 rows) | `Member::find_by_org_id_and_role(id, role)` | 66.5 µs | 66.3 µs | −0.3% (−1.4% to +0.7%) |
| 🔴 | Find in a materialized view | `MemberByName::find_first_by_name(name)` | 19.8 µs | 20.1 µs | +1.8% (+1.2% to +2.4%) |
| 🔴 | Find a page (100 rows) | `Post::find_by_community_id_paged(id)` | 180 µs | 184 µs | +2.4% (+1.4% to +3.4%) |
|  | Custom query (100 rows) | `find_post!(query, values)` | 178 µs | 178 µs | +0.1% (−0.4% to +0.6%) |
|  | Stream a partition (1,000 rows) | `Post::find_by_community_id(id)` | 1.63 ms | 1.63 ms | −0.1% (−1.0% to +0.8%) |
| 🟢 | Batch insert (100 rows) | `User::batch().append_inserts(users)` | 740 µs | 719 µs | −2.8% (−4.8% to −0.7%) |
|  | Batch update (100 rows) | `User::batch().append_updates(users)` | 774 µs | 784 µs | +1.3% (−0.7% to +3.4%) |
|  | Batch delete (100 rows) | `User::batch().append_deletes(users)` | 281 µs | 288 µs | +2.3% (−3.5% to +8.5%) |

🟢 Charybdis was faster, 🔴 the driver alone was faster. No mark: the 95% confidence interval includes zero.
