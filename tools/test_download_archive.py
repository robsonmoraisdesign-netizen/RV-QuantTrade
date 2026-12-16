import unittest
from download_archive import normalize

class ArchiveTests(unittest.TestCase):
    def test_microseconds(self):
        raw="1000000,100,102,99,101,1,1999999,1,1,1,1,0\n"
        self.assertEqual(normalize(raw,1000,2000,1000,True)[0][0],1000)

    def test_incomplete(self):
        with self.assertRaises(ValueError):
            normalize("1000,100,102,99,101,1,1999,1,1,1,1,0\n",1000,3000,1000,False)
