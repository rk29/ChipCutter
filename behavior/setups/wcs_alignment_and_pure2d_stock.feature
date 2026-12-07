@setups @wcs
Feature: Tilted CAD Work Coordinate System Alignment and Pure-2D Fixed-Box Stock Stability
  As a CNC Machinist
  I want to align a setup work coordinate system to a planar face and linear edge on a tilted CAD model and keep pure-2D fixed-box stock stationary when editing sketches
  So that tilted CAD imports resolve exact part bounds and stock allowances while pure-2D sketch coordinates stay anchored one-to-one with the work coordinate system

  Scenario: Aligning a setup work coordinate system to a planar face and linear edge on a tilted CAD model recovers exact part bounds and stock allowances
    Given a tilted 3D STEP model with generated part dimensions and a relative box stock with generated allowances
    When I align the setup work coordinate system to the model's primary planar face and longest linear edge with origin at stock top center
    Then the resolved work coordinate system is orthonormal and right-handed
    And the resolved setup recovers the exact part dimensions and stock allowances

  Scenario: Editing sketch geometry in a pure-2D fixed-box setup keeps stock and work coordinate system stationary while mapping sketch coordinates one-to-one
    Given a pure-2D project with a fixed-box raw stock and a sketch containing a circle at generated coordinates
    When I resolve the pure-2D setup before editing the sketch
    And I move the circle to new generated sketch coordinates
    And I re-resolve the pure-2D setup
    Then the raw stock bounds and work coordinate system origin remain completely stationary
    And the sketch coordinates map one-to-one into the work coordinate system before and after the edit
