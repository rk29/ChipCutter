@simulation @verification
Feature: Stock Simulation Crash and Gouge Detection
  As a CNC Machinist
  I want stock simulation to detect rapid crashes, target-part gouges, fixture collisions, tool holder collisions, and flute reach violations while permitting shallow spoilboard overcuts
  So that machining hazards are caught before running G-code on the machine

  Scenario: Sweeping a rapid move through uncut stock reports a critical rapid crash
    Given a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation
    And a configured rapid-below-stock-top fault
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then setup stock simulation reports critical rapid-crash diagnostic

  Scenario: Cutting into the target part beyond gouge tolerance reports a critical target-part gouge
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation
    And a configured over-tolerance-part-gouge fault
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then setup stock simulation reports critical target-part-gouge diagnostic

  Scenario: Striking a vise or clamp reports a critical fixture collision
    Given a 3-axis setup with rectangular-box stock
    And a workholding-clamp-overlapping-cut fixture
    When I configure a cutter pass encroaching into the setup fixture
    And I run setup stock simulation
    Then setup stock simulation reports critical fixture-collision diagnostic

  Scenario: Shallow cutting within a spoilboard's allowed overcut reports zero fixture collisions
    Given a 3-axis setup with rectangular-box stock
    And a spoilboard-with-allowed-overcut fixture
    When I configure a shallow through-cut within the spoilboard's allowed overcut
    And I run setup stock simulation
    Then setup stock simulation reports zero fixture-collisions

  Scenario: Colliding the tool holder with uncut stock reports a critical holder collision
    Given a 3-axis setup with deep-rectangular-box stock
    And a 2d-pocket operation with a short-stickout-endmill cutter
    And a configured short-stickout-deep-pocket fault
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then setup stock simulation reports critical tool-holder-collision diagnostic

  Scenario: Cutting deeper than the tool flute length reports a flute-reach diagnostic
    Given a 3-axis setup with rectangular-box stock
    And a facing operation with a short-flute-endmill cutter
    And a configured exceeding-flute-depth fault
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then setup stock simulation reports any flute-reach diagnostic
