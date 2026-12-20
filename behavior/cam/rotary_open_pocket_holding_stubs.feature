@cam @rotary @pocket
Feature: Indexed 3+1 Rotary Open-Pocket Holding Stub Preservation
  As a CNC Machinist
  I want indexed 3+1 open 2D pockets on rectangular bar stock to break cleanly past cross-axis bar corners while preserving axial holding stubs and respecting chuck and tailstock keep-out guards
  So that multi-face rotary bar stock parts remain safely supported on both ends without chuck or tailstock collisions

  Scenario: Indexed 3+1 open 2D pocket on rectangular bar stock clears cross-axis bar corners while preserving both axial holding stubs and respecting chuck and tailstock guards
    Given a stubbed-rotary-flat-bar 3D model
    And a indexed-3-plus-1 setup with rectangular-box-rotary stock
    And a rotary-chuck-and-tailstock fixture
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses indexed-open-flat-preserving-stubs
    When I generate toolpaths for the setup
    And I run 4th-axis-rotary stock simulation
    Then the indexed open pocket clears past the cross-axis bar corners
    And the indexed open pocket stays within the feature axial span plus overhang
    And every rotary cutting move stays clear of the rotary chuck and tailstock keep-out guards
    And simulated rotary stock preserves both unmachined axial holding stubs
    And 4th-axis-rotary stock simulation reports zero collisions
