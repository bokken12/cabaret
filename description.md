The test that writes and syncs in random orders was the slowest in the suite, running its three seeds one after another while mostly waiting on git. They now run at once, each on repositories of its own, with the same seeds and steps.

Alone, on a busy machine, it took about 6s before and 2.5s after in two runs of three; in the third the machine's load hid the gain. The rest of the diff is indentation.

Stacked on the merge-order test, which moves the random generator this uses into the fixture.