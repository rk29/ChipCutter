@gui @viewport
Feature: 3D Viewport Picking for Cutting Targets and Keep-Out Targets
  As a CNC Machinist
  I want viewport picking to select planar faces and cylindrical bores accurately into either cutting targets or keep-out targets
  So that I can assign machining geometry and keep-out regions directly on my CAD model

  Scenario: Viewport picking selects CAD faces and cylindrical bores accurately for either cutting targets or keep-out targets
    Given an open CAD model with planar faces and cylindrical through-holes in the 3D viewport
    When I pick a planar face and a cylindrical bore in the 3D viewport for cutting targets and for keep-out targets
    Then each viewport pick binds the exact targeted planar face or cylindrical bore into the matching cutting target or keep-out target
