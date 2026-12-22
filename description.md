Endorsing in Cabaret opens a change to review by all once every owner is done with it. An approval on GitHub is an endorsement too, but importing one never weighed that. Where the last owner approved on GitHub, the change stayed up for review by its owners, and those its obligations ask were not asked until someone widened it by hand.

A sync that imports an endorsement by someone who had not endorsed before now opens the change by the same rule as here. It does so once branches are synced, as that takes having the change and its parents, and before pushing, so everyone gets it at once. Where it cannot, the change is reported with those left apart.

The test covers the approval and the opening, not that a sync joins them, there being no way yet to point one at a stand-in for GitHub. I checked that once by hand, with a temporary patch that sent requests to a local server.

If a sync fails after importing an approval and before opening the change, the next does not try again, and it is left to be widened by hand.