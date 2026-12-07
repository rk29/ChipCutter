@simulation @verification
Feature: Stock Simulation Crash and Gouge Detection
  As a CNC Machinist
  I want stock simulation to detect rapid crashes, target-part gouges, fixture collisions, tool holder collisions, and flute reach violations while permitting shallow spoilboard overcuts
  So that machining hazards are caught before running G-code on the machine

  Scenario: Sweeping a rapid move through uncut stock reports a critical rapid crash
    Given a setup with uncut raw stock and an operation whose rapid clearance height drops below the stock top
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then stock simulation reports a critical rapid crash diagnostic

  Scenario: Cutting into the target part beyond gouge tolerance reports a critical target-part gouge
    Given a setup with a 3D part model and an operation cutting deeper into the part than the gouge tolerance
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then stock simulation reports a critical target-part gouge diagnostic

  Scenario: Striking a vise or clamp reports a critical fixture collision while shallow cutting within a spoilboard's allowed overcut does not
    Given a setup with raw stock, a workholding clamp overlapping the cut path, and a spoilboard with a positive allowed overcut
    When I configure a cutter pass encroaching into the setup fixture
    And I run stock simulation for the setup
    And I configure a shallow through-cut within the spoilboard's allowed overcut
    And I run stock simulation for the setup
    Then stock simulation reports a critical fixture collision diagnostic
    And stock simulation reports zero fixture collisions

  Scenario: Colliding the tool holder with uncut stock reports a critical holder collision
    Given a setup with deep uncut stock and a cutter whose stickout is shorter than the cut depth
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then stock simulation reports a critical tool holder collision diagnostic

  Scenario: Cutting deeper than the tool flute length reports a flute-reach diagnostic
    Given a setup with uncut stock and a single-depth cut deeper than the cutter flute length
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then stock simulation reports a flute-reach diagnostic
